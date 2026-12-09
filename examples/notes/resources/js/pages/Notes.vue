<script setup lang="ts">
import { Form, Head, Link, router } from '@inertiajs/vue3';
import { onBeforeUnmount, onMounted, ref } from 'vue';

interface Note {
    id: number;
    body: string;
    created_at: string;
}

interface Device {
    name: string | null;
    model: string | null;
    operatingSystem: string | null;
    osVersion: string | null;
    isVirtual: boolean | null;
}

interface Battery {
    batteryLevel: number | null;
    isCharging: boolean | null;
}

const props = defineProps<{
    notes: Note[];
    runtime: string;
    device: Device | null;
    battery: Battery | null;
}>();

// The time where Laravel runs, as it streams it: server-sent events from the app itself...
const time = ref<string | null>(null);
let clock: EventSource | undefined;

// ...and the device's answers, such as an alert's button, which arrive after Laravel's listeners
// have run.
const reload = () => router.reload();

onMounted(() => {
    clock = new EventSource('/clock');
    clock.addEventListener('update', (event) => (time.value = JSON.parse(event.data).time));
    document.addEventListener('native-event', reload);
});

onBeforeUnmount(() => {
    clock?.close();
    document.removeEventListener('native-event', reload);
});

const batteryText = () => {
    const battery = props.battery;
    if (battery?.batteryLevel == null) return '';
    return ` · battery ${Math.round(battery.batteryLevel * 100)}%${battery.isCharging ? ', charging' : ''}`;
};
</script>

<template>
    <Head title="Notes" />
    <main class="mx-auto flex min-h-screen max-w-xl flex-col gap-6 bg-white px-5 py-8 text-[#1b1b18]">
        <header class="flex flex-col gap-1">
            <h1 class="text-2xl font-semibold">Notes</h1>
            <p class="text-sm text-[#706f6c]">{{ runtime }}</p>
            <p class="text-xs text-[#706f6c]">
                Stored in SQLite wherever Laravel runs: in the app, or on your laptop in dev mode.
            </p>
            <p v-if="time" class="text-xs text-[#706f6c]">
                Laravel's clock, streamed live: <span class="font-mono tabular-nums text-[#1b1b18]">{{ time }}</span>
            </p>
        </header>

        <section v-if="device" class="flex flex-col gap-1 rounded-lg bg-[#fff2f2] p-3 text-sm">
            <p class="font-medium">{{ device.name ?? device.model }} {{ device.isVirtual ? '(emulator)' : '' }}</p>
            <p class="text-[#706f6c]">{{ device.operatingSystem }} {{ device.osVersion }}{{ batteryText() }}</p>
            <p class="text-xs text-[#706f6c]">From Laravel, through LaraNative's device functions.</p>
        </section>

        <Form
            v-slot="{ errors, processing }"
            action="/notes"
            method="post"
            reset-on-success
            class="flex flex-col gap-2"
        >
            <textarea
                name="body"
                rows="3"
                placeholder="Write something…"
                class="rounded-lg border border-[#19140035] p-3 text-base"
            />
            <p v-if="errors.body" class="text-sm text-red-600">{{ errors.body }}</p>
            <button
                type="submit"
                :disabled="processing"
                class="rounded-lg bg-[#1b1b18] px-4 py-3 font-medium text-white disabled:opacity-50"
            >
                {{ processing ? 'Saving…' : 'Save note' }}
            </button>
        </Form>

        <ul class="flex flex-col gap-3">
            <li
                v-for="note in notes"
                :key="note.id"
                class="flex items-start justify-between gap-3 rounded-lg border border-[#19140015] p-3"
            >
                <div class="flex flex-col gap-1">
                    <p class="whitespace-pre-wrap">{{ note.body }}</p>
                    <time class="text-xs text-[#706f6c]">{{ note.created_at }}</time>
                </div>
                <Link :href="`/notes/${note.id}`" method="delete" as="button" class="text-sm text-red-600">
                    Delete
                </Link>
            </li>
            <li v-if="notes.length === 0" class="text-sm text-[#706f6c]">No notes yet.</li>
        </ul>

        <Link
            v-if="notes.length > 0"
            href="/notes/clear"
            method="post"
            as="button"
            class="self-start text-sm text-red-600 underline"
        >
            Clear all
        </Link>
    </main>
</template>
