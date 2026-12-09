<script setup lang="ts">
import { ref } from 'vue';
import { openDevtools, usePreview } from '@/lib/preview';
import type { Device, Simulator } from '@/lib/types';

const screen = ref<HTMLCanvasElement | null>(null);
const preview = usePreview(screen);

defineExpose({
    /** The device's screen, with DevTools for its webview, if it has one of ours open; or a simulator's, view only. */
    open: (device: Device | Simulator) => {
        if ('udid' in device) {
            preview.open(device.udid, device.name, null, true);
            return;
        }
        const webview = device.webviews.find((webview) => webview.visible) ?? device.webviews[0] ?? null;
        preview.open(device.serial, device.model, webview);
    },
});
</script>

<template>
    <div v-show="preview.state.open" class="flex min-h-0 w-[420px] flex-none flex-col border-l border-line">
        <div class="flex items-center gap-1.5 border-b border-line px-2.5 py-2">
            <b class="truncate">{{ preview.state.title }}</b>
            <div class="grow" />
            <template v-if="preview.state.input">
                <button class="button small" title="The device's back button" @click="preview.back">Back</button>
                <button class="button small" title="The device's home button" @click="preview.home">Home</button>
            </template>
            <button
                v-if="preview.state.devtools"
                class="button small"
                title="Chrome's DevTools for the app's webview: its pages, not its native screens"
                @click="openDevtools(preview.state.devtools, preview.state.target)"
            >
                DevTools
            </button>
            <button class="button small" title="Close the preview" @click="preview.close">✕</button>
        </div>

        <div class="relative flex min-h-0 flex-1 items-center justify-center p-3.5">
            <div
                class="overflow-hidden rounded-[22px] border-[7px] border-black bg-black shadow-[0_0_0_1px_#333] focus-within:shadow-[0_0_0_2px_var(--color-info)]"
            >
                <canvas
                    ref="screen"
                    :class="[
                        'block max-h-[calc(100vh-170px)] w-[300px] touch-none object-contain outline-none select-none',
                        preview.state.input ? 'cursor-pointer' : 'cursor-default',
                        { invisible: preview.state.note },
                    ]"
                    :style="{
                        aspectRatio: preview.state.width
                            ? `${preview.state.width} / ${preview.state.height}`
                            : '9 / 19',
                    }"
                    tabindex="0"
                    @pointerdown="preview.pointerDown"
                    @pointerup="preview.pointerUp"
                    @pointercancel="preview.pointerUp"
                    @wheel="preview.wheel"
                    @keydown="preview.keydown"
                    @paste="preview.paste"
                />
            </div>
            <div class="absolute top-[45%] right-[30px] left-[30px] text-center text-dim">{{ preview.state.note }}</div>
        </div>

        <p v-if="preview.state.simulator" class="m-0 border-t border-line px-3 py-2 text-xs text-dim">
            The simulator's screen, a few times a second. View only: Xcode has no supported way to tap or type on a
            simulator from here, so use the Simulator app for that.
        </p>
        <p v-else class="m-0 border-t border-line px-3 py-2 text-xs text-dim">
            The device's screen, as it is. Click to tap, drag to swipe, hold to press and hold, scroll to swipe, and
            type while it's selected.
        </p>
    </div>
</template>
