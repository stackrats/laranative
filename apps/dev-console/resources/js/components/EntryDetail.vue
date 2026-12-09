<script setup lang="ts">
import { type Entry, KIND_LABELS, levelTone, time } from '@/lib/entries';

defineProps<{ entry: Entry }>();
defineEmits<{ close: [] }>();
</script>

<template>
    <div class="w-[400px] flex-none overflow-auto border-l border-line p-3">
        <button class="button float-right" @click="$emit('close')">Close</button>
        <h3 class="mt-0 mb-3 text-sm font-semibold">
            {{ KIND_LABELS[entry.kind] ?? entry.kind }} · {{ time(entry.at) }}
        </h3>

        <pre v-if="entry.kind === 'server'" class="detail">{{ entry.message }}</pre>
        <template v-else-if="entry.kind === 'console'">
            <p :class="levelTone(entry.level)">{{ entry.message }}</p>
            <p class="text-dim">{{ entry.source ? `${entry.source} · ${entry.device}` : entry.device }}</p>
            <pre v-if="entry.stack" class="detail">{{ entry.stack }}</pre>
        </template>
        <pre v-else class="detail">{{ JSON.stringify(entry, null, 2) }}</pre>
    </div>
</template>

<style scoped>
.detail {
    white-space: pre-wrap;
    word-break: break-word;
    font-family: var(--font-mono);
    font-size: 12px;
    background: var(--color-sunk);
    border: 1px solid var(--color-line);
    border-radius: 6px;
    padding: 10px;
}
</style>
