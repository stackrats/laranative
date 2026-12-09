<script setup lang="ts">
import { duration, type Entry, firstError, KIND_LABELS, levelTone, shortSource, statusTone, time } from '@/lib/entries';

defineProps<{ entry: Entry; selected: boolean }>();
defineEmits<{ pick: [] }>();

const brief = (value: unknown): string => JSON.stringify(value).slice(0, 120);
</script>

<template>
    <div
        :class="[
            'grid cursor-pointer grid-cols-[70px_62px_1fr_auto] items-baseline gap-2.5 border-b border-line/60 px-3 py-[5px]',
            selected ? 'bg-picked' : 'hover:bg-hover',
        ]"
        @click="$emit('pick')"
    >
        <span class="text-dim">{{ time(entry.at) }}</span>
        <span class="text-[11px] text-dim">{{ KIND_LABELS[entry.kind] ?? entry.kind }}</span>

        <span class="min-w-0 truncate">
            <template v-if="entry.kind === 'request'">
                {{ entry.method }} {{ entry.path }}
                <span v-if="entry.inertia" class="ml-1.5 text-dim">inertia</span>
                <span v-if="entry.location" class="ml-1.5 text-dim">→ {{ entry.location }}</span>
            </template>
            <template v-else-if="entry.kind === 'native_call'">
                {{ entry.function }}<span class="ml-1.5 text-dim">{{ brief(entry.parameters) }}</span>
            </template>
            <template v-else-if="entry.kind === 'native_event'">
                ← {{ entry.event.split('\\').pop()
                }}<span class="ml-1.5 text-dim">{{ JSON.stringify(entry.payload) }}</span>
            </template>
            <template v-else-if="entry.kind === 'log'">
                <span :class="levelTone(entry.level)">{{ entry.message }}</span>
                <span class="ml-1.5 text-dim">{{ entry.target }}</span>
            </template>
            <template v-else-if="entry.kind === 'console'">
                <span :class="levelTone(entry.level)">{{ entry.message }}</span>
                <span class="ml-1.5 text-dim">{{ shortSource(entry.source) }}</span>
            </template>
            <template v-else-if="entry.kind === 'server'">
                <span v-if="entry.state === 'failed'" class="text-bad">
                    ✗ The app didn't build or stopped: {{ firstError(entry.message) }}
                </span>
                <span v-else-if="entry.state === 'running'" class="text-ok">✓ {{ entry.message }}</span>
                <span v-else class="text-dim">⏳ {{ entry.message }}…</span>
            </template>
            <template v-else-if="entry.kind === 'phone'">
                📱 {{ entry.device }} {{ entry.ready ? 'ready' : entry.connected ? 'connected' : 'disconnected' }}
            </template>
        </span>

        <span>
            <template v-if="entry.kind === 'request'">
                <span :class="statusTone(entry.status)">{{ entry.status }}</span>
                <span class="ml-1.5 text-dim">{{ duration(entry.duration_us) }}</span>
            </template>
            <template v-else-if="entry.kind === 'native_call'">
                <span v-if="entry.error" class="text-bad">✗ {{ entry.error }}</span>
                <span v-else class="text-ok">✓</span>
                <span class="ml-1.5 text-dim">{{ duration(entry.duration_us) }}</span>
            </template>
            <span v-else-if="entry.kind === 'log'" :class="levelTone(entry.level) || 'text-dim'">{{
                entry.level
            }}</span>
            <template v-else-if="entry.kind === 'console'">
                <span class="text-dim">{{ entry.device }}</span>
                <span :class="['ml-1.5', levelTone(entry.level) || 'text-dim']">{{ entry.level }}</span>
            </template>
        </span>
    </div>
</template>
