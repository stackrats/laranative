// The preview: a device's screen as it is, native screens and pages alike, filmed by the device
// (`screenrecord`'s H.264, which the dev server passes on at /_laranative/screen/<serial>) and
// decoded here with WebCodecs. Clicks are taps, drags swipe, a held click long-presses, and keys
// type, all as the device's own input.
//
// An iOS simulator's screen comes a JPEG at a time instead (`simctl io screenshot`), at the same
// address by its UDID, and is view only: Xcode's `simctl` has no way to tap or type on it.

import { onBeforeUnmount, reactive, type Ref } from 'vue';

/** Android's key codes for the keys the preview passes on. */
const KEYS: Record<string, number> = {
    Enter: 66,
    Backspace: 67,
    Delete: 112,
    Tab: 61,
    Escape: 4,
    ArrowLeft: 21,
    ArrowUp: 19,
    ArrowRight: 22,
    ArrowDown: 20,
};

/** A click that moves less than this, in the device's pixels, is a tap... */
const TAP_DISTANCE = 24;
/** ...unless it's held this long, which is a long press. */
const LONG_PRESS_MS = 450;

/** Chrome's DevTools for a webview, from the console's own address. */
export function openDevtools(base: string, target: string): void {
    window.open(`${base}?ws=${location.host}/_laranative/cdp/${encodeURIComponent(target)}`, '_blank');
}

interface Size {
    width: number;
    height: number;
    device: { width: number; height: number };
    /** `jpeg` for a simulator's screenshots, one to a message; H.264 otherwise. */
    format?: 'h264' | 'jpeg';
    /** Whether the screen takes taps and typing. */
    input?: boolean;
}

/** The video's NAL units, from the bytes as they come, each without its start code. */
class Units {
    private pending = new Uint8Array(0);

    push(bytes: Uint8Array): Uint8Array[] {
        const joined = new Uint8Array(this.pending.length + bytes.length);
        joined.set(this.pending);
        joined.set(bytes, this.pending.length);

        // Where each unit starts: after a 00 00 01 (or 00 00 00 01)...
        const starts: { code: number; unit: number }[] = [];
        for (let i = 0; i + 2 < joined.length; i++) {
            if (joined[i] === 0 && joined[i + 1] === 0 && joined[i + 2] === 1) {
                starts.push({ code: i > 0 && joined[i - 1] === 0 ? i - 1 : i, unit: i + 3 });
                i += 2;
            }
        }
        // ...each ending where the next starts: the last waits for the one after it.
        const units: Uint8Array[] = [];
        for (let i = 0; i + 1 < starts.length; i++) units.push(joined.slice(starts[i].unit, starts[i + 1].code));
        this.pending = starts.length ? joined.slice(starts[starts.length - 1].code) : joined;
        return units;
    }
}

const START = new Uint8Array([0, 0, 0, 1]);

function annexB(...units: Uint8Array[]): Uint8Array {
    const out = new Uint8Array(units.reduce((total, unit) => total + START.length + unit.length, 0));
    let at = 0;
    for (const unit of units) {
        out.set(START, at);
        out.set(unit, at + START.length);
        at += START.length + unit.length;
    }
    return out;
}

/** The codec WebCodecs is to decode, as its sequence parameter set names it: `avc1.PPCCLL`. */
function codecOf(sps: Uint8Array): string {
    const hex = (byte: number) => byte.toString(16).padStart(2, '0');
    return `avc1.${hex(sps[1])}${hex(sps[2])}${hex(sps[3])}`;
}

export function usePreview(canvas: Ref<HTMLCanvasElement | null>) {
    const state = reactive({
        open: false,
        serial: '',
        title: '',
        /** The webview to open DevTools on, if the device has one of ours. */
        devtools: null as string | null,
        target: '',
        note: '',
        width: 0,
        height: 0,
        /** An iOS simulator's screen, rather than an Android device's. */
        simulator: false,
        /** Whether clicks and keys go to the device: not a simulator's. */
        input: true,
    });

    let socket: WebSocket | null = null;
    let decoder: VideoDecoder | null = null;
    let size: Size | null = null;
    let units = new Units();
    let sps: Uint8Array | null = null;
    let pps: Uint8Array | null = null;
    let keyed = false;
    // A simulator's screenshots: the one being drawn, and the latest to draw after it...
    let images = false;
    let drawing = false;
    let waiting: ArrayBuffer | null = null;

    function send(input: Record<string, unknown>) {
        if (state.input && socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(input));
    }

    function draw(frame: VideoFrame) {
        const context = canvas.value?.getContext('2d');
        if (context && canvas.value) context.drawImage(frame, 0, 0, canvas.value.width, canvas.value.height);
        frame.close();
        state.note = '';
    }

    function decode(unit: Uint8Array) {
        const type = unit[0] & 0x1f;
        if (type === 7) {
            sps = unit;
            const codec = codecOf(unit);
            if (!decoder || decoder.state === 'closed') {
                // Its parameters come once, as the video starts: a decoder that fails starts it again...
                decoder = new VideoDecoder({ output: draw, error: () => setTimeout(reopen, 500) });
            }
            if (decoder.state !== 'configured') decoder.configure({ codec, optimizeForLatency: true });
            return;
        }
        if (type === 8) {
            pps = unit;
            return;
        }
        if (!decoder || decoder.state !== 'configured' || (type !== 5 && type !== 1)) return;
        // A key frame carries the parameter sets with it; the frames after it need one first...
        if (type === 5 && sps && pps) {
            keyed = true;
            decoder.decode(
                new EncodedVideoChunk({
                    type: 'key',
                    timestamp: performance.now() * 1000,
                    data: annexB(sps, pps, unit),
                }),
            );
        } else if (keyed) {
            decoder.decode(
                new EncodedVideoChunk({ type: 'delta', timestamp: performance.now() * 1000, data: annexB(unit) }),
            );
        }
    }

    /** Draw a simulator's screenshot, skipping to the latest when they come faster than that. */
    async function show(data: ArrayBuffer, ws: WebSocket) {
        if (drawing) {
            waiting = data;
            return;
        }
        drawing = true;
        try {
            const image = await createImageBitmap(new Blob([data], { type: 'image/jpeg' }));
            const context = canvas.value?.getContext('2d');
            if (ws === socket && context && canvas.value) {
                context.drawImage(image, 0, 0, canvas.value.width, canvas.value.height);
                state.note = '';
            }
            image.close();
        } catch {
            // One that doesn't decode is passed over: the next is a whole screen too.
        }
        drawing = false;
        if (waiting && ws === socket) {
            const next = waiting;
            waiting = null;
            void show(next, ws);
        }
    }

    function open(
        serial: string,
        title: string,
        webview: { target: string; devtools: string | null } | null,
        simulator = false,
    ) {
        close();
        Object.assign(state, {
            open: true,
            serial,
            title,
            devtools: webview?.devtools ?? null,
            target: webview?.target ?? '',
            note: 'Connecting…',
            simulator,
            input: !simulator,
        });
        if (!simulator && typeof VideoDecoder === 'undefined') {
            state.note = "This browser can't decode the device's video: use Chrome, Edge or Safari.";
            return;
        }
        units = new Units();
        sps = pps = null;
        keyed = false;
        images = simulator;
        drawing = false;
        waiting = null;
        const ws = new WebSocket(`ws://${location.host}/_laranative/screen/${encodeURIComponent(serial)}`);
        ws.binaryType = 'arraybuffer';
        socket = ws;
        ws.onmessage = (event) => {
            if (ws !== socket) return;
            if (typeof event.data === 'string') {
                const message = JSON.parse(event.data) as Size & { error?: string; still?: string };
                if (message.error) {
                    state.note = message.error;
                    return;
                }
                // The screen as it was when the preview opened, until it changes and the video
                // shows it...
                if (message.still) {
                    const still = new Image();
                    still.onload = () => {
                        const context = canvas.value?.getContext('2d');
                        if (ws !== socket || !context || !canvas.value) return;
                        context.drawImage(still, 0, 0, canvas.value.width, canvas.value.height);
                        state.note = '';
                    };
                    still.src = message.still;
                    return;
                }
                size = message;
                images = message.format === 'jpeg';
                state.input = message.input !== false;
                state.width = message.width;
                state.height = message.height;
                if (canvas.value) {
                    canvas.value.width = message.width;
                    canvas.value.height = message.height;
                }
                return;
            }
            if (images) void show(event.data as ArrayBuffer, ws);
            else for (const unit of units.push(new Uint8Array(event.data as ArrayBuffer))) decode(unit);
        };
        ws.onclose = () => {
            if (ws === socket && state.open && !state.note)
                state.note = state.simulator
                    ? 'The simulator went away. Preview it again once it’s booted.'
                    : 'The device went away. Preview it again once it’s back.';
        };
    }

    function reopen() {
        if (state.open)
            open(
                state.serial,
                state.title,
                state.target ? { target: state.target, devtools: state.devtools } : null,
                state.simulator,
            );
    }

    function close() {
        state.open = false;
        socket?.close();
        socket = null;
        if (decoder && decoder.state !== 'closed') decoder.close();
        decoder = null;
        size = null;
    }

    /** Where `event` is on the device's own screen, in its pixels. */
    function onDevice(event: MouseEvent): [number, number] {
        const rect = (event.target as HTMLElement).getBoundingClientRect();
        const device = size?.device ?? { width: 1, height: 1 };
        const x = ((event.clientX - rect.left) / rect.width) * device.width;
        const y = ((event.clientY - rect.top) / rect.height) * device.height;
        return [
            Math.round(Math.min(Math.max(x, 0), device.width - 1)),
            Math.round(Math.min(Math.max(y, 0), device.height - 1)),
        ];
    }

    let down: { at: [number, number]; time: number } | null = null;

    function pointerDown(event: PointerEvent) {
        if (!state.input) return;
        (event.target as HTMLElement).setPointerCapture(event.pointerId);
        (event.target as HTMLElement).focus();
        down = { at: onDevice(event), time: performance.now() };
    }

    function pointerUp(event: PointerEvent) {
        if (!down) return;
        const [x, y] = onDevice(event);
        const held = Math.round(performance.now() - down.time);
        const [x1, y1] = down.at;
        down = null;
        if (Math.hypot(x - x1, y - y1) < TAP_DISTANCE) {
            if (held < LONG_PRESS_MS) send({ tap: [x1, y1] });
            else send({ swipe: [x1, y1, x1, y1, held] });
        } else {
            send({ swipe: [x1, y1, x, y, Math.max(120, held)] });
        }
    }

    function wheel(event: WheelEvent) {
        if (!state.input) return;
        event.preventDefault();
        const [x, y] = onDevice(event);
        const height = size?.device.height ?? 1000;
        const by = Math.max(-height / 3, Math.min(height / 3, -event.deltaY * 2));
        send({ swipe: [x, y, x, Math.round(Math.min(Math.max(y + by, 0), height - 1)), 200] });
    }

    function keydown(event: KeyboardEvent) {
        if (!state.input || event.metaKey || event.ctrlKey || event.altKey) return;
        if (event.key.length === 1) {
            event.preventDefault();
            send({ text: event.key });
        } else if (KEYS[event.key]) {
            event.preventDefault();
            send({ key: KEYS[event.key] });
        }
    }

    function paste(event: ClipboardEvent) {
        if (!state.input) return;
        event.preventDefault();
        send({ text: event.clipboardData?.getData('text') ?? '' });
    }

    const back = () => send({ key: 4 });
    const home = () => send({ key: 3 });

    onBeforeUnmount(close);

    return { state, open, close, back, home, pointerDown, pointerUp, wheel, keydown, paste };
}
