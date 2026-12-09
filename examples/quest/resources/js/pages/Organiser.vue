<script setup lang="ts">
import { Form, Link } from '@inertiajs/vue3';
import Layout from '@/components/Layout.vue';
import { useShared } from '@/lib/quest';

interface Made {
    id: number;
    code: string;
    title: string;
    local: boolean;
    checkpoints: number;
    runs: number;
    results: number;
}

defineProps<{
    unlocked: boolean;
    needsKey: boolean;
    quests: Made[];
}>();

const { inApp } = useShared();

const sure = (event: Event, question: string) => {
    if (!window.confirm(question)) event.preventDefault();
};
</script>

<template>
    <Layout title="Organiser mode" back="/" back-label="Quest">
        <template v-if="unlocked" #actions>
            <Link href="/organiser/lock" method="post" as="button" class="text-sm font-semibold text-muted">Lock</Link>
        </template>

        <section class="flex flex-col gap-2">
            <h1 class="text-3xl leading-tight font-black tracking-tight">Organiser mode</h1>
            <p class="text-muted">
                Make quests, print their codes, see the answers, and reset a quest to play it again.
            </p>
        </section>

        <!-- Locked: a face or fingerprint in the app, the organiser key on the website -->
        <Form
            v-if="!unlocked"
            v-slot="{ processing }"
            action="/organiser/unlock"
            method="post"
            class="flex flex-col gap-3 rounded-3xl bg-white p-5 shadow-sm ring-1 ring-ink/5"
        >
            <label v-if="needsKey" class="flex flex-col gap-1">
                <span class="text-sm font-bold">Organiser key</span>
                <input
                    id="key"
                    name="key"
                    type="password"
                    autocomplete="current-password"
                    class="rounded-2xl border-2 border-ink/10 bg-paper px-4 py-3 focus:border-grape focus:outline-none"
                />
            </label>
            <button
                type="submit"
                :disabled="processing"
                class="flex items-center justify-center gap-2 rounded-2xl bg-grape px-4 py-4 font-bold text-white disabled:opacity-50"
            >
                <svg viewBox="0 0 24 24" class="size-5" fill="none" stroke="currentColor" stroke-width="2">
                    <rect x="5" y="11" width="14" height="10" rx="2" />
                    <path d="M8 11V8a4 4 0 0 1 8 0v3" />
                </svg>
                {{ inApp ? 'Unlock with your face or fingerprint' : 'Open organiser mode' }}
            </button>
        </Form>

        <template v-else>
            <Link
                href="/organiser/quests/new"
                class="rounded-3xl bg-grape px-6 py-4 text-center text-lg font-bold text-white"
            >
                Make a quest
            </Link>

            <ul class="flex flex-col gap-3">
                <li
                    v-for="quest in quests"
                    :key="quest.id"
                    class="flex flex-col gap-3 rounded-3xl bg-white p-5 shadow-sm ring-1 ring-ink/5"
                >
                    <div class="flex items-start justify-between gap-3">
                        <div class="flex flex-col">
                            <span class="text-lg font-black">{{ quest.title }}</span>
                            <span class="text-sm text-muted">
                                {{ quest.checkpoints }} checkpoints · {{ quest.runs }} played here<span
                                    v-if="quest.local"
                                >
                                    · {{ quest.results }} on the leaderboard</span
                                >
                            </span>
                        </div>
                        <span class="rounded-full bg-sun/30 px-3 py-1 font-mono text-xs font-bold tracking-widest">
                            {{ quest.code }}
                        </span>
                    </div>
                    <div class="flex flex-wrap gap-2 text-sm font-bold">
                        <Link
                            v-if="quest.local"
                            :href="`/organiser/quests/${quest.id}`"
                            class="rounded-full bg-grape/10 px-4 py-2 text-grape"
                        >
                            Answers and codes
                        </Link>
                        <Link
                            v-if="quest.runs > 0"
                            :href="`/organiser/quests/${quest.id}/reset`"
                            method="post"
                            as="button"
                            class="rounded-full bg-ink/5 px-4 py-2"
                            @click="sure($event, `Reset ${quest.title}? Its progress here, photos and recordings go.`)"
                        >
                            Reset progress
                        </Link>
                        <Link
                            :href="`/organiser/quests/${quest.id}`"
                            method="delete"
                            as="button"
                            class="rounded-full px-4 py-2 text-rose-600"
                            @click="sure($event, `Delete ${quest.title}, with its leaderboard?`)"
                        >
                            Delete
                        </Link>
                    </div>
                </li>
            </ul>
        </template>
    </Layout>
</template>
