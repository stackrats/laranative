<script setup lang="ts">
import { Form, Link } from '@inertiajs/vue3';
import Layout from '@/components/Layout.vue';

// The website's front page, in a browser. Quests are played in the app, on native screens; here,
// a quest's code leads to its join page and leaderboard.
defineProps<{
    code: string | null;
}>();
</script>

<template>
    <Layout title="Quest">
        <section class="flex flex-col gap-1 pt-2">
            <h1 class="text-3xl leading-tight font-black">Quest</h1>
            <p class="text-muted">
                Find the checkpoints with your team before time runs out. Type your quest’s code to see it, and its
                leaderboard.
            </p>
        </section>

        <Form
            v-slot="{ errors, processing }"
            action="/join"
            method="post"
            class="flex flex-col gap-3 rounded-3xl bg-white p-5 shadow-sm ring-1 ring-ink/5"
        >
            <label class="flex flex-col gap-1">
                <span class="text-sm font-bold">Its code</span>
                <input
                    id="code"
                    name="code"
                    :value="code ?? ''"
                    autocapitalize="characters"
                    autocomplete="off"
                    placeholder="PARK42"
                    class="rounded-2xl border-2 border-ink/10 bg-paper px-4 py-3 font-mono text-xl tracking-[0.3em] uppercase focus:border-grape focus:outline-none"
                />
            </label>
            <p v-if="errors.code" class="text-sm text-rose-600">{{ errors.code }}</p>
            <button
                type="submit"
                :disabled="processing"
                class="rounded-2xl bg-ink px-4 py-3 font-bold text-white disabled:opacity-50"
            >
                {{ processing ? 'Joining…' : 'Join' }}
            </button>
        </Form>

        <Link href="/organiser" class="self-center text-sm font-semibold text-muted underline underline-offset-4">
            Organiser mode
        </Link>
    </Layout>
</template>
