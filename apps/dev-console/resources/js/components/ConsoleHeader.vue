<script setup lang="ts">
import { computed } from 'vue';
import { firstError } from '@/lib/entries';
import type { ServerState } from '@/lib/types';

const props = defineProps<{
    app: string;
    server: { state: ServerState; message: string | null };
    phone: string | null;
    phoneReady: boolean;
    stream: 'connecting' | 'live' | 'stopped';
}>();

const SERVER: Record<ServerState, [string, string]> = {
    building: ['warn', 'Building…'],
    running: ['ok', 'Running'],
    failed: ['bad', 'Build failed'],
};

const server = computed(() => SERVER[props.server.state] ?? ['', props.server.state]);
const STREAM = {
    connecting: ['', 'Connecting…'],
    live: ['ok', 'Live'],
    stopped: ['bad', 'laranative dev stopped'],
} as const;
</script>

<template>
    <header class="flex items-center gap-2.5 border-b border-line bg-panel px-4 py-2.5">
        <div class="mr-1 flex items-center gap-2 text-sm font-bold">
            <svg class="size-[22px] flex-none" viewBox="10 10 80 80" aria-hidden="true">
                <rect x="10" y="10" width="80" height="80" rx="24" fill="#f53003" />
                <path d="M30 28H43V57H70V70H36A6 6 0 0 1 30 64Z" fill="#fff" />
                <circle cx="63.5" cy="34.5" r="8.6" fill="none" stroke="#fff" stroke-width="3.6" />
                <circle cx="63.5" cy="34.5" r="3.4" fill="#fff" />
            </svg>
            <span><span class="text-accent">Lara</span>Native</span>
        </div>
        <span class="pill plain">{{ app }}</span>
        <span
            :class="['pill', server[0]]"
            :title="props.server.state === 'failed' ? firstError(props.server.message) : undefined"
        >
            {{ server[1] }}
        </span>
        <span :class="['pill', phoneReady ? 'ok' : phone ? 'warn' : '']">{{ phone ?? 'No phone' }}</span>
        <div class="grow" />
        <span :class="['pill', STREAM[stream][0]]">{{ STREAM[stream][1] }}</span>
    </header>
</template>
