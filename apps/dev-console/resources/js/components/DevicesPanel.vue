<script setup lang="ts">
import { router } from '@inertiajs/vue3';
import { computed, ref, watch } from 'vue';
import { openDevtools } from '@/lib/preview';
import type { Device, DeviceMessage, Devices, Pairing, Simulator } from '@/lib/types';

const props = defineProps<{ devices: Devices; pairing: Pairing | null; devApp: boolean }>();
const emit = defineEmits<{ preview: [device: Device | Simulator] }>();

const message = ref<DeviceMessage>({});
const pairingClosed = ref(false);

const stopped = computed(() => props.devices.emulators.filter((emulator) => !emulator.running));
const pairingDone = computed(() => ['paired', 'failed', 'expired'].includes(props.pairing?.state ?? ''));

// A new pairing opens its panel again...
watch(
    () => props.pairing?.name,
    () => (pairingClosed.value = false),
);

function kind(device: Device): string {
    return device.emulator ? 'Emulator' : device.wireless ? 'Wi-Fi' : 'USB';
}

/** Ask the dev server to do something, saying what's happening until it answers. */
function post(url: string, waiting: string) {
    message.value = { message: waiting };
    router.post(
        url,
        {},
        {
            only: ['devices', 'pairing'],
            preserveScroll: true,
            preserveState: true,
            onFlash: (flash) => {
                message.value = (flash.device as DeviceMessage | undefined) ?? {};
            },
            onNetworkError: () => {
                message.value = { error: "laranative dev didn't answer: is it still running?" };
            },
        },
    );
}

const act = (device: Device, action: string, waiting: string) =>
    post(`/_laranative/devices/${encodeURIComponent(device.serial)}/${action}`, waiting);

const pair = () => post('/_laranative/pairing', '');
</script>

<template>
    <div>
        <h3 class="mb-2 text-xs font-semibold text-dim">Devices</h3>

        <p v-if="!devices.adb" class="my-1 text-dim">
            Install Android SDK Platform-Tools (<code>adb</code>) to see Android phones and emulators here.
        </p>
        <template v-else>
            <p v-if="!devices.devices.length" class="my-1 text-dim">
                No Android phones or emulators yet. Plug in a phone with USB debugging on, or start an emulator.
            </p>
            <div
                v-for="device in devices.devices"
                :key="device.serial"
                class="mb-2 rounded-lg border border-line bg-sunk px-2.5 py-2"
            >
                <div class="flex flex-wrap items-baseline gap-1.5">
                    <b>{{ device.model }}</b>
                    <span class="text-dim">
                        {{ kind(device) }}{{ device.android ? ` · Android ${device.android}` : ''
                        }}{{ device.usb ? ' · reaches this server through adb' : '' }}
                    </span>
                </div>

                <p v-if="device.state === 'unauthorized'" class="my-1 text-dim">
                    Allow USB debugging on the phone: it asks when it's plugged in.
                </p>
                <p v-else-if="device.state !== 'device'" class="my-1 text-dim">{{ device.state }}…</p>
                <template v-else>
                    <div
                        v-for="webview in device.webviews"
                        :key="webview.target"
                        class="mt-2 border-t border-line pt-2"
                    >
                        <div class="[overflow-wrap:anywhere]">{{ webview.title || webview.package }}</div>
                        <div class="text-dim">{{ webview.package }}{{ webview.visible ? '' : ' · not on screen' }}</div>
                        <div v-if="webview.devtools" class="mt-1.5 flex flex-wrap gap-1.5">
                            <button
                                v-if="webview.devtools"
                                class="button small"
                                @click="openDevtools(webview.devtools, webview.target)"
                            >
                                DevTools
                            </button>
                        </div>
                    </div>
                    <p v-if="!device.webviews.length" class="my-1 text-dim">
                        No app open that can be inspected. Debug builds of LaraNative Dev and your app can.
                    </p>
                    <div class="mt-1.5 flex flex-wrap gap-1.5">
                        <button
                            class="button small"
                            title="The device's screen, here: tap and type on it"
                            @click="emit('preview', device)"
                        >
                            Preview
                        </button>
                        <button
                            class="button small"
                            :title="`Open this app in LaraNative Dev on the device: no QR code needed${device.usb ? ', and no Wi-Fi' : ''}`"
                            @click="act(device, 'connect', 'Opening…')"
                        >
                            Open in LaraNative Dev
                        </button>
                        <button
                            v-if="devApp"
                            class="button small"
                            @click="act(device, 'install-dev-app', 'Installing LaraNative Dev: this takes a minute…')"
                        >
                            Install LaraNative Dev
                        </button>
                    </div>
                </template>
            </div>
        </template>

        <div
            v-for="iphone in devices.iphones"
            :key="iphone.udid"
            class="mb-2 rounded-lg border border-line bg-sunk px-2.5 py-2"
        >
            <div class="flex flex-wrap items-baseline gap-1.5">
                <b>{{ iphone.name }}</b>
                <span class="text-dim">
                    USB{{ iphone.ios ? ` · iOS ${iphone.ios}` : ''
                    }}{{ iphone.connected ? ' · reaches this server through the cable' : '' }}
                </span>
            </div>
            <p v-if="!iphone.connected" class="my-1 text-dim">
                Scan the Connect code with LaraNative Dev: it uses the cable when the Wi-Fi doesn't reach this server.
            </p>
        </div>

        <template v-if="devices.xcode">
            <div
                v-for="simulator in devices.simulators"
                :key="simulator.udid"
                class="mb-2 rounded-lg border border-line bg-sunk px-2.5 py-2"
            >
                <div class="flex flex-wrap items-baseline gap-1.5">
                    <b>{{ simulator.name }}</b>
                    <span class="text-dim">Simulator · {{ simulator.runtime }}</span>
                </div>
                <p class="my-1 text-dim">View only: Xcode has no supported way to tap or type on it from here.</p>
                <div class="mt-1.5 flex flex-wrap gap-1.5">
                    <button
                        class="button small"
                        title="The simulator's screen, here, a few times a second"
                        @click="emit('preview', simulator)"
                    >
                        Preview
                    </button>
                </div>
            </div>
            <p v-if="!devices.simulators.length" class="my-1 text-dim">
                No iOS simulators running. <code>laranative run ios</code> starts one.
            </p>
            <p class="mt-1 mb-2.5 text-dim">
                Only simulators mirror here: showing an iPhone's screen needs tools Xcode doesn't include.
            </p>
        </template>

        <template v-if="devices.adb">
            <template v-if="stopped.length">
                <p class="mt-2.5 mb-1 text-dim">Emulators</p>
                <div v-for="emulator in stopped" :key="emulator.name" class="my-1 flex items-center gap-2">
                    <span class="flex-1 [overflow-wrap:anywhere]">{{ emulator.name.replace(/_/g, ' ') }}</span>
                    <button
                        class="button small"
                        @click="
                            post(
                                `/_laranative/emulators/${encodeURIComponent(emulator.name)}/start`,
                                'Starting the emulator…',
                            )
                        "
                    >
                        Start
                    </button>
                </div>
            </template>

            <div class="mt-1.5 flex flex-wrap gap-1.5">
                <button class="button small" title="Preview and DevTools without a cable" @click="pair">
                    Pair a phone over Wi-Fi
                </button>
            </div>

            <div v-if="pairing && !pairingClosed" class="mt-2.5">
                <div v-if="!pairingDone" class="qr" v-html="pairing.qr" />
                <ol class="steps">
                    <li>
                        On the phone, on the same Wi-Fi: <b>Settings → Developer options → Wireless debugging</b>, and
                        turn it on
                    </li>
                    <li>Tap <b>Pair device with QR code</b>, and scan this</li>
                </ol>
                <p :class="['my-1', pairing.state === 'paired' ? 'text-ok' : pairingDone ? 'text-bad' : 'text-dim']">
                    {{ pairing.state === 'waiting' ? 'Waiting for the phone to scan the code…' : pairing.message }}
                </p>
                <button class="button small" @click="pairingClosed = true">Close</button>
            </div>
        </template>

        <p v-if="message.error || message.message" :class="['mt-1.5', message.error ? 'text-bad' : 'text-dim']">
            {{ message.error ?? message.message }}
        </p>
    </div>
</template>
