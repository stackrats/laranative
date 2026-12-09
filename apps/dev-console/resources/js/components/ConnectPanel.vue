<script setup lang="ts">
import { computed, ref } from 'vue';
import type { Overview } from '@/lib/types';

const props = defineProps<{ overview: Overview; phone: string | null; phoneReady: boolean }>();

// One code at a time, so the phone's camera can't pick up the wrong one...
const install = ref(typeof location !== 'undefined' && location.hash === '#get-app');
const copied = ref(false);

const status = computed(() => {
    if (props.phoneReady) return `Development environment ready on ${props.phone}.`;
    if (props.phone) return `${props.phone} connected. Opening the app…`;
    return 'Scan with LaraNative Dev on the same Wi-Fi.';
});

async function copy() {
    await navigator.clipboard.writeText(props.overview.link);
    copied.value = true;
    setTimeout(() => (copied.value = false), 1500);
}
</script>

<template>
    <div>
        <h3 class="mb-2 text-xs font-semibold text-dim">LaraNative Dev</h3>
        <div class="mb-2.5 flex gap-1">
            <button :class="['button flex-1', { on: !install }]" @click="install = false">Connect</button>
            <button
                :class="['button flex-1', { on: install }]"
                title="Install LaraNative Dev on the phone"
                @click="install = true"
            >
                Get the app
            </button>
        </div>

        <div v-if="!install">
            <div class="qr" v-html="overview.qr" />
            <p class="my-2 text-dim" role="status" aria-live="polite">{{ status }}</p>
            <button class="button" @click="copy">{{ copied ? 'Copied' : 'Copy link' }}</button>
        </div>

        <div v-else-if="overview.dev_app">
            <div class="qr" v-html="overview.dev_app.qr" />
            <ol class="steps">
                <li>Scan with the <b>phone's camera</b>, on the same Wi-Fi, and open the link</li>
                <li>
                    Open the downloaded <b>LaraNative-Dev.apk</b>. If Android asks, allow your browser to
                    <b>install unknown apps</b>
                </li>
                <li>Open LaraNative Dev, then come back to <b>Connect</b> and scan that code with it</li>
            </ol>
            <p class="my-2 text-dim">
                Or open
                <a :href="overview.dev_app.url" target="_blank" class="[overflow-wrap:anywhere]">{{
                    overview.dev_app.url
                }}</a>
                on the phone.
            </p>
        </div>

        <p v-else class="mb-2 text-dim">
            This dev server has no LaraNative Dev APK to offer. Put one at
            <code>~/.laranative/dev-client/LaraNative-Dev.apk</code>, or set <code>LARANATIVE_DEV_APK</code> to one,
            then restart <code>laranative dev</code>.
        </p>
    </div>
</template>
