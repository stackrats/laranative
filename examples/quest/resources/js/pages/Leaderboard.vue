<script setup lang="ts">
import { usePoll } from '@inertiajs/vue3';
import Layout from '@/components/Layout.vue';
import { type Download, duration, type Result } from '@/lib/quest';

defineProps<{
    quest: Download;
    results: Result[];
    total: number;
}>();

// Results arrive as teams finish: the board keeps up, on a phone or on a big screen...
usePoll(10_000);

const medals = ['bg-sun text-ink', 'bg-slate-300 text-ink', 'bg-amber-600 text-white'];
</script>

<template>
    <Layout :title="`${quest.title}: leaderboard`" back="/" back-label="Quest">
        <section class="flex flex-col gap-1">
            <span class="text-sm font-bold text-grape">Leaderboard</span>
            <h1 class="text-3xl leading-tight font-black tracking-tight">{{ quest.title }}</h1>
            <p class="text-sm text-muted">
                {{ results.length }} {{ results.length === 1 ? 'team' : 'teams' }} · up to {{ total }} points
            </p>
        </section>

        <ol class="flex flex-col gap-3">
            <li
                v-for="(result, index) in results"
                :key="result.id"
                class="flex items-center gap-4 rounded-3xl bg-white p-4 shadow-sm ring-1 ring-ink/5"
            >
                <span
                    class="flex size-11 shrink-0 items-center justify-center rounded-full text-lg font-black"
                    :class="medals[index] ?? 'bg-ink/5 text-muted'"
                >
                    {{ index + 1 }}
                </span>
                <span class="flex flex-1 flex-col">
                    <span class="text-lg font-bold">{{ result.team }}</span>
                    <span class="text-sm text-muted">{{ result.found }} found · {{ duration(result.seconds) }}</span>
                </span>
                <span class="text-2xl font-black text-grape">{{ result.points }}</span>
            </li>
        </ol>
        <p v-if="results.length === 0" class="rounded-3xl bg-white p-6 text-center text-muted ring-1 ring-ink/5">
            No one's finished yet. Who'll be first?
        </p>
    </Layout>
</template>
