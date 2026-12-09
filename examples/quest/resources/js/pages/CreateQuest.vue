<script setup lang="ts">
import { useForm } from '@inertiajs/vue3';
import { ref } from 'vue';
import KindIcon from '@/components/KindIcon.vue';
import Layout from '@/components/Layout.vue';
import { type Kind, kinds } from '@/lib/quest';

interface Checkpoint {
    title: string;
    clue: string;
    kind: Kind;
    answer: string;
    points: number;
    latitude: number | null;
    longitude: number | null;
}

const blank = (kind: Kind = 'photo'): Checkpoint => ({
    title: '',
    clue: '',
    kind,
    answer: '',
    points: 10,
    latitude: null,
    longitude: null,
});

const form = useForm({
    title: '',
    intro: '',
    minutes: 30 as number | null,
    checkpoints: [blank('scan'), blank('answer'), blank('photo')],
});

const error = (index: number, field: string) =>
    (form.errors as Record<string, string | undefined>)[`checkpoints.${index}.${field}`];

// Where a checkpoint is, from where the organiser stands: the browser's location, if they allow it.
const locating = ref<number | null>(null);
const here = (checkpoint: Checkpoint, index: number) => {
    locating.value = index;
    navigator.geolocation.getCurrentPosition(
        (position) => {
            checkpoint.latitude = Number(position.coords.latitude.toFixed(6));
            checkpoint.longitude = Number(position.coords.longitude.toFixed(6));
            locating.value = null;
        },
        () => (locating.value = null),
        { enableHighAccuracy: true, timeout: 15_000 },
    );
};

const submit = () => form.post('/organiser/quests');
</script>

<template>
    <Layout title="Make a quest" back="/organiser" back-label="Organiser">
        <h1 class="text-3xl leading-tight font-black tracking-tight">Make a quest</h1>

        <form class="flex flex-col gap-5" @submit.prevent="submit">
            <section class="flex flex-col gap-3 rounded-3xl bg-white p-5 shadow-sm ring-1 ring-ink/5">
                <label class="flex flex-col gap-1">
                    <span class="text-sm font-bold">Title</span>
                    <input
                        v-model="form.title"
                        placeholder="Park Quest"
                        class="rounded-2xl border-2 border-ink/10 bg-paper px-4 py-3 focus:border-grape focus:outline-none"
                    />
                    <span v-if="form.errors.title" class="text-sm text-rose-600">{{ form.errors.title }}</span>
                </label>
                <label class="flex flex-col gap-1">
                    <span class="text-sm font-bold">Welcome</span>
                    <textarea
                        v-model="form.intro"
                        rows="2"
                        placeholder="Six checkpoints around the park, in any order."
                        class="rounded-2xl border-2 border-ink/10 bg-paper px-4 py-3 focus:border-grape focus:outline-none"
                    />
                </label>
                <label class="flex flex-col gap-1">
                    <span class="text-sm font-bold">Time limit, in minutes</span>
                    <input
                        v-model.number="form.minutes"
                        type="number"
                        min="1"
                        max="600"
                        placeholder="None"
                        class="w-32 rounded-2xl border-2 border-ink/10 bg-paper px-4 py-3 focus:border-grape focus:outline-none"
                    />
                    <span v-if="form.errors.minutes" class="text-sm text-rose-600">{{ form.errors.minutes }}</span>
                </label>
            </section>

            <section
                v-for="(checkpoint, index) in form.checkpoints"
                :key="index"
                class="flex flex-col gap-3 rounded-3xl bg-white p-5 shadow-sm ring-1 ring-ink/5"
            >
                <div class="flex items-center justify-between">
                    <span class="font-black">Checkpoint {{ index + 1 }}</span>
                    <button
                        v-if="form.checkpoints.length > 1"
                        type="button"
                        class="text-sm font-semibold text-rose-600"
                        @click="form.checkpoints.splice(index, 1)"
                    >
                        Remove
                    </button>
                </div>
                <div class="grid grid-cols-2 gap-2">
                    <button
                        v-for="(about, kind) in kinds"
                        :key="kind"
                        type="button"
                        class="flex items-center gap-2 rounded-2xl px-3 py-2 text-sm font-bold ring-2"
                        :class="checkpoint.kind === kind ? `${about.colour} ring-current` : 'text-muted ring-ink/5'"
                        @click="checkpoint.kind = kind"
                    >
                        <KindIcon :kind="kind" class="size-4" />
                        {{ about.label }}
                    </button>
                </div>
                <input
                    v-model="checkpoint.title"
                    placeholder="Its name: The old gate"
                    class="rounded-2xl border-2 border-ink/10 bg-paper px-4 py-3 focus:border-grape focus:outline-none"
                />
                <span v-if="error(index, 'title')" class="text-sm text-rose-600">{{ error(index, 'title') }}</span>
                <textarea
                    v-model="checkpoint.clue"
                    rows="2"
                    placeholder="The clue: Where the gardeners keep their gate"
                    class="rounded-2xl border-2 border-ink/10 bg-paper px-4 py-3 focus:border-grape focus:outline-none"
                />
                <span v-if="error(index, 'clue')" class="text-sm text-rose-600">{{ error(index, 'clue') }}</span>
                <template v-if="checkpoint.kind === 'answer'">
                    <input
                        v-model="checkpoint.answer"
                        placeholder="The answer"
                        class="rounded-2xl border-2 border-sun bg-sun/10 px-4 py-3 focus:outline-none"
                    />
                    <span v-if="error(index, 'answer')" class="text-sm text-rose-600">{{
                        error(index, 'answer')
                    }}</span>
                </template>
                <p v-if="checkpoint.kind === 'scan'" class="text-sm text-muted">
                    It gets a code of its own to print and hide there.
                </p>
                <div class="flex flex-wrap items-center gap-3 text-sm">
                    <label class="flex items-center gap-2">
                        <span class="font-bold">Points</span>
                        <input
                            v-model.number="checkpoint.points"
                            type="number"
                            min="1"
                            max="100"
                            class="w-20 rounded-xl border-2 border-ink/10 bg-paper px-3 py-1.5"
                        />
                    </label>
                    <button
                        type="button"
                        class="rounded-full bg-ink/5 px-3 py-1.5 font-semibold"
                        @click="here(checkpoint, index)"
                    >
                        {{
                            locating === index
                                ? 'Finding you…'
                                : checkpoint.latitude !== null
                                  ? `At ${checkpoint.latitude}, ${checkpoint.longitude}`
                                  : "It's where I am"
                        }}
                    </button>
                </div>
            </section>

            <button
                type="button"
                class="rounded-3xl border-2 border-dashed border-grape/40 px-6 py-4 font-bold text-grape"
                @click="form.checkpoints.push(blank())"
            >
                Add a checkpoint
            </button>
            <span v-if="form.errors.checkpoints" class="text-sm text-rose-600">{{ form.errors.checkpoints }}</span>

            <button
                type="submit"
                :disabled="form.processing"
                class="rounded-3xl bg-grape px-6 py-4 text-lg font-bold text-white disabled:opacity-50"
            >
                {{ form.processing ? 'Making it…' : 'Make the quest' }}
            </button>
        </form>
    </Layout>
</template>
