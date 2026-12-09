// Android's WebView never gives native code the body of a request it intercepts, so a form's
// POST would reach Laravel empty. This script sends each same-origin request body to the app over
// Tauri's IPC first, then sends the request with an id the bridge uses to put the body back. That
// covers fetch and XMLHttpRequest (Inertia's), and plain HTML forms, which it sends with fetch.
(() => {
    if (window.__laranativeBodies) return;
    window.__laranativeBodies = true;

    const HEADER = 'x-laranative-request-id';
    const COMMAND = 'laranative_stash_body';
    let sequence = 0;

    const isSameOrigin = (url) => new URL(url, location.href).origin === location.origin;
    const hasBody = (method) => !/^(GET|HEAD)$/i.test(method || 'GET');

    const toBase64 = (bytes) => {
        let binary = '';
        for (let i = 0; i < bytes.length; i += 0x8000) {
            binary += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
        }
        return btoa(binary);
    };

    // Returns the id to send, or null when there's no body to keep...
    const stash = async (bytes) => {
        if (!bytes.length) return null;
        const id = `${Date.now().toString(36)}-${(sequence++).toString(36)}-${Math.random().toString(36).slice(2)}`;
        await window.__TAURI_INTERNALS__.invoke(COMMAND, { id, body: toBase64(bytes) });
        return id;
    };

    const originalFetch = window.fetch;
    window.fetch = async function (input, init) {
        const request = new Request(input, init);
        if (!hasBody(request.method) || !isSameOrigin(request.url)) return originalFetch.call(this, input, init);

        const id = await stash(new Uint8Array(await request.clone().arrayBuffer()));
        if (id === null) return originalFetch.call(this, input, init);

        const headers = new Headers(request.headers);
        headers.set(HEADER, id);
        return originalFetch.call(this, request.url, {
            method: request.method,
            headers,
            credentials: request.credentials,
            redirect: request.redirect,
            signal: request.signal,
        });
    };

    const xhr = XMLHttpRequest.prototype;
    const { open, send, setRequestHeader } = xhr;

    xhr.open = function (method, url, ...rest) {
        this.__nativeRust = { method, url: String(url), contentType: null };
        return open.call(this, method, url, ...rest);
    };

    xhr.setRequestHeader = function (name, value) {
        if (this.__nativeRust && name.toLowerCase() === 'content-type') this.__nativeRust.contentType = value;
        return setRequestHeader.call(this, name, value);
    };

    xhr.send = function (body) {
        const pending = this.__nativeRust;
        if (body == null || !pending || !hasBody(pending.method) || !isSameOrigin(pending.url)) {
            return send.call(this, body);
        }

        // Encode the body the way the browser would, including a multipart boundary...
        const encoded = new Request(new URL(pending.url, location.href), { method: pending.method, body });
        encoded
            .arrayBuffer()
            .then((buffer) => stash(new Uint8Array(buffer)))
            .then((id) => {
                if (id === null) return send.call(this, body);
                setRequestHeader.call(this, HEADER, id);
                const contentType = encoded.headers.get('content-type');
                if (!pending.contentType && contentType) setRequestHeader.call(this, 'Content-Type', contentType);
                send.call(this, null);
            })
            .catch(() => send.call(this, body));
    };

    // A plain form posting to the app goes with fetch, which keeps its body, and its answer
    // becomes the page, as the browser's own submit would make it: a redirect comes back as a
    // page that goes on to its target, so what it flashes shows once...
    const submitForm = (form, submitter) => {
        const attribute = (name) => submitter?.getAttribute(`form${name}`) ?? form.getAttribute(name);
        const method = (attribute('method') || 'get').toLowerCase();
        const action = new URL(attribute('action') || location.href, location.href);
        const target = attribute('target');
        if (!hasBody(method) || method === 'dialog' || !isSameOrigin(action.href) || (target && target !== '_self')) {
            return false;
        }

        let data;
        try {
            data = new FormData(form, submitter);
        } catch {
            data = new FormData(form);
            if (submitter?.name) data.append(submitter.name, submitter.value);
        }
        const multipart = (attribute('enctype') || '').toLowerCase() === 'multipart/form-data';
        const body = multipart ? data : new URLSearchParams([...data].map(([key, value]) => [key, typeof value === 'string' ? value : value.name]));
        window
            .fetch(action.href, { method: method.toUpperCase(), body, headers: { Accept: 'text/html,application/xhtml+xml' } })
            .then((response) => response.text())
            .then((html) => {
                history.pushState(null, '', action.href);
                document.open();
                document.write(html);
                document.close();
            })
            .catch((error) => console.error('Submitting the form failed', error));
        return true;
    };

    // On the window, the submit's last stop, so the page's own handlers decide first (Inertia's,
    // and any on the document)...
    window.addEventListener('submit', (event) => {
        if (!event.defaultPrevented && event.target instanceof HTMLFormElement && submitForm(event.target, event.submitter)) {
            event.preventDefault();
        }
    });

    // form.submit() doesn't fire the submit event...
    const nativeSubmit = HTMLFormElement.prototype.submit;
    HTMLFormElement.prototype.submit = function () {
        if (!submitForm(this, null)) nativeSubmit.call(this);
    };
})();
