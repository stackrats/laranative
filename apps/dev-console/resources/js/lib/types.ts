// The console's props, as the dev server describes them (apps/dev-console/src/server.rs, and the
// engine's devices module for the devices and pairing).

export type ServerState = 'building' | 'running' | 'failed';

export interface Overview {
    app: string;
    link: string;
    qr: string;
    phone: string | null;
    phone_ready: boolean;
    server: { state: ServerState; message: string | null };
    dev_app: { url: string; qr: string } | null;
}

export interface Webview {
    target: string;
    package: string;
    title: string;
    url: string;
    devtools: string | null;
    ours: boolean;
    visible: boolean;
}

export interface Device {
    serial: string;
    model: string;
    emulator: boolean;
    wireless: boolean;
    state: string;
    android: string | null;
    avd: string | null;
    usb: boolean;
    webviews: Webview[];
}

/** An iPhone or iPad plugged into this computer. */
export interface Iphone {
    udid: string;
    name: string;
    /** Such as `26.5`, once it has said. */
    ios: string | null;
    /** Whether LaraNative Dev uses the cable. */
    connected: boolean;
}

/** An iOS simulator booted on this Mac: the console shows its screen, view only. */
export interface Simulator {
    udid: string;
    name: string;
    /** Such as `iOS 26.5`. */
    runtime: string;
}

export interface Devices {
    adb: boolean;
    devices: Device[];
    emulators: { name: string; running: boolean }[];
    iphones: Iphone[];
    /** Whether this is a Mac with Xcode, whose booted simulators are listed. */
    xcode: boolean;
    simulators: Simulator[];
}

export interface Pairing {
    name: string;
    state: 'waiting' | 'pairing' | 'paired' | 'failed' | 'expired';
    message: string;
    qr: string;
}

/** What a device's button did, flashed for the page that follows. */
export interface DeviceMessage {
    message?: string;
    error?: string;
}
