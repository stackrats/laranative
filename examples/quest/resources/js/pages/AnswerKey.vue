<script setup lang="ts">
import Layout from '@/components/Layout.vue';
import KindIcon from '@/components/KindIcon.vue';
import { type Kind, kinds } from '@/lib/quest';

interface Entry {
    id: number;
    position: number;
    title: string;
    clue: string;
    kind: Kind;
    points: number;
    answer: string | null;
    qr: string | null;
}

defineProps<{
    quest: { id: number; code: string; title: string; intro: string; minutes: number | null };
    checkpoints: Entry[];
    joinUrl: string | null;
    joinQr: string | null;
}>();

const print = () => window.print();
</script>

<template>
    <Layout :title="`${quest.title}: answers and codes`" back="/organiser" back-label="Organiser">
        <template #actions>
            <button class="no-print rounded-full bg-ink px-4 py-1.5 text-sm font-bold text-white" @click="print">
                Print
            </button>
        </template>

        <section class="flex flex-col gap-1">
            <span class="text-sm font-bold text-grape">Answers and codes</span>
            <h1 class="text-3xl leading-tight font-black tracking-tight">{{ quest.title }}</h1>
            <p class="no-print text-sm text-muted">
                Print this page: the join code goes at the start line, and each scan checkpoint's code is hidden at its
                place. Keep the answers to yourself!
            </p>
        </section>

        <section
            v-if="joinQr"
            class="flex break-inside-avoid flex-col items-center gap-2 rounded-3xl bg-white p-6 text-center shadow-sm ring-1 ring-ink/5"
        >
            <span class="text-sm font-bold text-muted">Start here: scan to join</span>
            <img :src="joinQr" alt="The quest's join code" class="size-56" />
            <span class="font-mono text-3xl font-black tracking-[0.3em]">{{ quest.code }}</span>
            <span class="text-xs break-all text-muted">{{ joinUrl }}</span>
        </section>

        <ol class="flex flex-col gap-3">
            <li
                v-for="checkpoint in checkpoints"
                :key="checkpoint.id"
                class="flex break-inside-avoid flex-col gap-3 rounded-3xl bg-white p-5 shadow-sm ring-1 ring-ink/5"
            >
                <div class="flex items-center gap-3">
                    <span
                        class="flex size-10 shrink-0 items-center justify-center rounded-2xl"
                        :class="kinds[checkpoint.kind].colour"
                    >
                        <KindIcon :kind="checkpoint.kind" class="size-5" />
                    </span>
                    <span class="flex flex-col">
                        <span class="font-black">{{ checkpoint.position }}. {{ checkpoint.title }}</span>
                        <span class="text-sm text-muted"
                            >{{ kinds[checkpoint.kind].label }} · {{ checkpoint.points }} points</span
                        >
                    </span>
                </div>
                <p class="text-sm">{{ checkpoint.clue }}</p>
                <p v-if="checkpoint.answer" class="rounded-2xl bg-sun/25 px-4 py-2 font-bold">
                    Answer: {{ checkpoint.answer }}
                </p>
                <img
                    v-if="checkpoint.qr"
                    :src="checkpoint.qr"
                    :alt="`The code for ${checkpoint.title}`"
                    class="size-48 self-center"
                />
            </li>
        </ol>
    </Layout>
</template>
