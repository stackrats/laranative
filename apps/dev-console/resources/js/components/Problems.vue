<script setup lang="ts">
import type { Problem } from '@/lib/entries';

defineProps<{ problems: Problem[] }>();
</script>

<template>
    <div class="border-b border-line">
        <div
            v-for="problem in problems"
            :key="problem.title"
            :class="[
                'flex gap-2.5 border-b px-4 py-2',
                problem.tone === 'bad' ? 'border-bad-line bg-bad-tint' : 'border-warn-line bg-warn-tint',
            ]"
        >
            <span aria-hidden="true">⚠</span>
            <div>
                <strong class="block">{{ problem.title }}</strong>
                <span class="text-dim">{{ problem.text }}</span>
            </div>
        </div>
    </div>
</template>
