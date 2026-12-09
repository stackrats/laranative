<script setup lang="ts">
import { Link } from '@inertiajs/vue3';
import Layout from '@/components/Layout.vue';
import { type Download, duration, type Result } from '@/lib/quest';

defineProps<{
    quest: Download;
    joinUrl: string;
    appUrl: string;
    leaderboard: Result[];
    organiser: boolean;
}>();
</script>

<template>
    <Layout :title="quest.title">
        <section class="flex flex-col gap-2 pt-2">
            <span class="text-sm font-bold text-grape">You're invited to a quest</span>
            <h1 class="text-4xl leading-tight font-black tracking-tight">{{ quest.title }}</h1>
            <p v-if="quest.intro" class="text-muted">{{ quest.intro }}</p>
            <p class="text-sm font-semibold">
                {{ quest.checkpoints.length }} checkpoints<span v-if="quest.minutes">
                    · {{ quest.minutes }} minutes</span
                >
            </p>
        </section>

        <section
            class="flex flex-col items-center gap-4 rounded-3xl bg-white p-6 text-center shadow-sm ring-1 ring-ink/5"
        >
            <img :src="`/join/${quest.code}/qr`" alt="The quest's join code" class="size-56" />
            <p class="text-sm text-muted">Scan it with the Quest app, or type the code:</p>
            <span class="rounded-2xl bg-sun/30 px-5 py-2 font-mono text-3xl font-black tracking-[0.3em]">
                {{ quest.code }}
            </span>
            <a :href="appUrl" class="w-full rounded-2xl bg-grape px-4 py-4 font-bold text-white">
                Open in the Quest app
            </a>
            <p class="text-xs break-all text-muted">{{ joinUrl }}</p>
        </section>

        <section v-if="leaderboard.length" class="flex flex-col gap-2">
            <h2 class="text-sm font-bold text-muted">Leaderboard</h2>
            <ol class="flex flex-col gap-2">
                <li
                    v-for="(result, index) in leaderboard"
                    :key="result.id"
                    class="flex items-center gap-3 rounded-2xl bg-white px-4 py-3 ring-1 ring-ink/5"
                >
                    <span class="w-6 font-black text-grape">{{ index + 1 }}</span>
                    <span class="flex-1 font-bold">{{ result.team }}</span>
                    <span class="text-sm text-muted">{{ result.points }} pts · {{ duration(result.seconds) }}</span>
                </li>
            </ol>
            <Link :href="`/leaderboard/${quest.code}`" class="self-center text-sm font-semibold text-grape">
                The whole leaderboard
            </Link>
        </section>

        <Link v-if="organiser" href="/organiser" class="self-center text-sm font-semibold text-muted underline">
            Organiser mode
        </Link>
    </Layout>
</template>
