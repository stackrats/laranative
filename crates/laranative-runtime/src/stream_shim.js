// A webview gets a custom scheme's response whole, so a response that streams, such as server-sent
// events, would never arrive. The app's own streaming requests go over Tauri's IPC instead: its
// head, then each piece of its body as it comes, through a channel. That's fetch with
// `Accept: text/event-stream` (Laravel's useStream) or `X-LaraNative-Stream`, and EventSource
// (useEventStream). Everything else stays as it was.
(() => {
    if (window.__laranativeStreams) return;
    window.__laranativeStreams = true;

    const internals = () => window.__TAURI_INTERNALS__;
    const isSameOrigin = (url) => new URL(url, location.href).origin === location.origin;
    const streams = (headers) =>
        (headers.get('accept') || '').includes('text/event-stream') || headers.has('x-laranative-stream');

    const toBase64 = (bytes) => {
        let binary = '';
        for (let i = 0; i < bytes.length; i += 0x8000) {
            binary += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
        }
        return btoa(binary);
    };

    // The response, as soon as its head arrives, with a body that fills as pieces come...
    const stream = async (request) => {
        const bytes = new Uint8Array(await request.arrayBuffer());
        const signal = request.signal;
        if (signal?.aborted) throw new DOMException('The request was aborted.', 'AbortError');

        return new Promise((resolve, reject) => {
            let id = null;
            let body = null;
            let head = false;
            let finished = false;
            const cancel = () => {
                if (id !== null) internals().invoke('laranative_stream_cancel', { id }).catch(() => {});
            };
            const readable = new ReadableStream({
                start: (controller) => {
                    body = controller;
                },
                cancel,
            });

            // Tauri numbers a channel's messages, which can arrive out of order...
            let next = 0;
            let end = null;
            const waiting = new Map();
            let callback = null;
            const finish = () => {
                if (finished) return;
                finished = true;
                internals().unregisterCallback?.(callback);
                if (head) body.close();
                else reject(new TypeError('Failed to fetch'));
            };
            // The head, then the body's parts as bytes, then `{ end: true }`: on phones Tauri never
            // ends a channel itself, so the shell says when the body has...
            const deliver = (message) => {
                if (!head) {
                    head = true;
                    const empty = [101, 204, 205, 304].includes(message.status);
                    resolve(new Response(empty ? null : readable, { status: message.status, headers: message.headers }));
                } else if (message && !(message instanceof ArrayBuffer) && message.end === true) {
                    finish();
                } else if (!finished) {
                    body.enqueue(new Uint8Array(message));
                }
            };
            callback = internals().transformCallback((payload) => {
                if (payload.end) end = payload.index;
                else waiting.set(payload.index, payload.message);
                while (waiting.has(next)) {
                    const message = waiting.get(next);
                    waiting.delete(next);
                    next += 1;
                    deliver(message);
                }
                if (end !== null && next >= end) finish();
            });

            signal?.addEventListener('abort', () => {
                cancel();
                if (finished) return;
                finished = true;
                const aborted = new DOMException('The request was aborted.', 'AbortError');
                if (head) body.error(aborted);
                else reject(aborted);
            });

            internals()
                .invoke('laranative_stream', {
                    url: request.url,
                    method: request.method,
                    headers: [...request.headers],
                    body: bytes.length ? toBase64(bytes) : null,
                    channel: `__CHANNEL__:${callback}`,
                })
                .then((answer) => {
                    id = answer.id;
                    if (signal?.aborted) cancel();
                })
                .catch((error) => {
                    finished = true;
                    reject(new TypeError(String(error)));
                });
        });
    };

    const originalFetch = window.fetch;
    window.fetch = function (input, init) {
        const request = new Request(input, init);
        if (!isSameOrigin(request.url) || !streams(request.headers)) return originalFetch.call(this, input, init);
        return stream(request);
    };

    // EventSource over that fetch, as the spec reads a stream: events, ids, retries...
    const NativeEventSource = window.EventSource;
    class EventSource extends EventTarget {
        static CONNECTING = 0;
        static OPEN = 1;
        static CLOSED = 2;
        CONNECTING = 0;
        OPEN = 1;
        CLOSED = 2;

        constructor(url, options = {}) {
            super();
            if (!isSameOrigin(url)) return new NativeEventSource(url, options);
            this.url = new URL(url, location.href).href;
            this.withCredentials = Boolean(options.withCredentials);
            this.readyState = 0;
            this.onopen = null;
            this.onmessage = null;
            this.onerror = null;
            this.lastEventId = '';
            this.retry = 3000;
            this.aborter = null;
            this.connect();
        }

        async connect() {
            this.aborter = new AbortController();
            const headers = { Accept: 'text/event-stream', 'Cache-Control': 'no-cache' };
            if (this.lastEventId) headers['Last-Event-ID'] = this.lastEventId;
            try {
                const response = await window.fetch(this.url, { headers, signal: this.aborter.signal });
                const type = response.headers.get('content-type') || '';
                if (!response.ok || !type.includes('text/event-stream') || !response.body) {
                    this.readyState = 2;
                    this.fire(new Event('error'));
                    return;
                }
                this.readyState = 1;
                this.fire(new Event('open'));
                await this.read(response.body.getReader());
            } catch (error) {
                if (error?.name === 'AbortError' && this.readyState === 2) return;
            }
            if (this.readyState === 2) return;
            this.readyState = 0;
            this.fire(new Event('error'));
            setTimeout(() => this.readyState === 0 && this.connect(), this.retry);
        }

        async read(reader) {
            const decoder = new TextDecoder();
            let buffer = '';
            let data = '';
            let type = '';
            for (;;) {
                const { value, done } = await reader.read();
                if (done) return;
                buffer += decoder.decode(value, { stream: true });
                const lines = buffer.split(/\r\n|\r|\n/);
                buffer = lines.pop();
                for (const line of lines) {
                    if (line === '') {
                        if (data) {
                            this.fire(
                                new MessageEvent(type || 'message', {
                                    data: data.slice(0, -1),
                                    lastEventId: this.lastEventId,
                                    origin: location.origin,
                                }),
                            );
                        }
                        data = '';
                        type = '';
                        continue;
                    }
                    if (line.startsWith(':')) continue;
                    const colon = line.indexOf(':');
                    const field = colon < 0 ? line : line.slice(0, colon);
                    let value = colon < 0 ? '' : line.slice(colon + 1);
                    if (value.startsWith(' ')) value = value.slice(1);
                    if (field === 'data') data += `${value}\n`;
                    else if (field === 'event') type = value;
                    else if (field === 'id' && !value.includes('\0')) this.lastEventId = value;
                    else if (field === 'retry' && /^\d+$/.test(value)) this.retry = Number(value);
                }
            }
        }

        fire(event) {
            this.dispatchEvent(event);
            const handler = this[`on${event.type}`];
            if (typeof handler === 'function') handler.call(this, event);
        }

        close() {
            this.readyState = 2;
            this.aborter?.abort();
        }
    }
    window.EventSource = EventSource;
})();
