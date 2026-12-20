<script setup lang="ts">
import { router, usePoll } from '@inertiajs/vue3';
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue';
import ConnectPanel from '@/components/ConnectPanel.vue';
import ConsoleHeader from '@/components/ConsoleHeader.vue';
import DevicesPanel from '@/components/DevicesPanel.vue';
import EntryDetail from '@/components/EntryDetail.vue';
import EntryRow from '@/components/EntryRow.vue';
import PreviewPanel from '@/components/PreviewPanel.vue';
import Problems from '@/components/Problems.vue';
import { type Entry, isProblem, problems, TABS } from '@/lib/entries';
import type { Device, Devices, Overview, Pairing, ServerState, Simulator } from '@/lib/types';

const props = defineProps<{ overview: Overview; devices: Devices; pairing: Pairing | null }>();

/** How many entries the page keeps, and shows. */
const KEEP = 3000;
const SHOW = 1000;

// The feed, kept as it comes; `version` says when to show it again, which pausing holds back...
const kept = new Map<number, Entry>();
const version = ref(0);
const paused = ref(false);
const tab = ref('all');
const filter = ref('');
const showAssets = ref(false);
const selected = ref<number | null>(null);
const stream = ref<'connecting' | 'live' | 'stopped'>('connecting');

// What the header says, from the page's props and then the feed...
const phone = ref(props.overview.phone);
const phoneReady = ref(props.overview.phone_ready);
const server = ref<{ state: ServerState; message: string | null }>(props.overview.server);
watch(
    () => props.overview,
    (overview) => {
        phone.value = overview.phone;
        phoneReady.value = overview.phone_ready;
        server.value = overview.server;
    },
);

const entries = shallowRef<Entry[]>([]);
watch(version, () => (entries.value = [...kept.values()]));

const hiddenAsset = (entry: Entry) => entry.kind === 'request' && entry.asset && !showAssets.value;
const needle = computed(() => filter.value.toLowerCase());
const rows = computed(() => {
    const holds = TABS.find((each) => each.id === tab.value)?.holds ?? (() => true);
    return entries.value
        .filter(
            (entry) =>
                holds(entry) &&
                !hiddenAsset(entry) &&
                (!needle.value || JSON.stringify(entry).toLowerCase().includes(needle.value)),
        )
        .reverse()
        .slice(0, SHOW);
});
const tabs = computed(() =>
    TABS.map((each) => ({
        ...each,
        count: entries.value.filter((entry) => each.holds(entry) && !hiddenAsset(entry)).length,
        problems: entries.value.filter((entry) => each.holds(entry) && isProblem(entry)).length,
    })),
);
const found = computed(() => problems(entries.value));
const detail = computed(() => {
    void version.value;
    return selected.value === null ? null : (kept.get(selected.value) ?? null);
});

function add(entry: Entry) {
    kept.set(entry.id, entry);
    if (kept.size > KEEP) kept.delete(kept.keys().next().value!);
    if (entry.kind === 'phone') {
        phone.value = entry.connected ? entry.device : null;
        phoneReady.value = entry.ready;
    }
    if (entry.kind === 'server') server.value = { state: entry.state, message: entry.message };
    if (!paused.value) version.value++;
}

function togglePause() {
    paused.value = !paused.value;
    version.value++;
}

function clear() {
    kept.clear();
    selected.value = null;
    version.value++;
}

// --- The feed, live from the dev server ---

let source: EventSource | null = null;
onMounted(() => {
    source = new EventSource('/_laranative/stream');
    source.onopen = () => {
        // It sends everything it has kept each time it connects...
        kept.clear();
        version.value++;
        stream.value = 'live';
        router.reload({ only: ['overview', 'devices'] });
    };
    source.addEventListener('entry', (event) => add(JSON.parse((event as MessageEvent).data) as Entry));
    source.onerror = () => (stream.value = 'stopped');
});
onBeforeUnmount(() => source?.close());

// The devices, and how a pairing is going, every two seconds...
usePoll(2000, { only: ['devices', 'pairing'] });

// --- The preview ---

const preview = ref<InstanceType<typeof PreviewPanel> | null>(null);
const openPreview = (device: Device | Simulator) => preview.value?.open(device);
</script>

<template>
    <div class="grid h-screen grid-rows-[auto_auto_1fr]">
        <ConsoleHeader :app="overview.app" :server="server" :phone="phone" :phone-ready="phoneReady" :stream="stream" />
        <Problems :problems="found" />

        <main class="grid min-h-0 grid-cols-[290px_1fr]">
            <aside class="flex flex-col gap-[18px] overflow-auto border-r border-line p-4">
                <ConnectPanel :overview="overview" :phone="phone" :phone-ready="phoneReady" />
                <DevicesPanel
                    :devices="devices"
                    :pairing="pairing"
                    :dev-app="overview.dev_app !== null"
                    @preview="openPreview"
                />
                <div>
                    <h3 class="mb-2 text-xs font-semibold text-dim">If the phone can't connect</h3>
                    <div class="flex gap-2 text-dim">
                        1.
                        <span
                            >Phone and computer on <b class="font-medium text-ink">the same Wi-Fi</b> (not a guest
                            network)</span
                        >
                    </div>
                    <div class="flex gap-2 text-dim">
                        2.
                        <span>
                            Allow <b class="font-medium text-ink">Nearby devices</b> for LaraNative Dev (Android 17,
                            some OPPO and other phones)
                        </span>
                    </div>
                    <div class="flex gap-2 text-dim">
                        3.
                        <span>
                            Use LaraNative Dev 0.1.3 or later and scan the current code. The phone checks the server key
                            before connecting. If Wi-Fi is blocked, try USB debugging.
                        </span>
                    </div>
                </div>
            </aside>

            <section class="grid min-h-0 grid-rows-[auto_1fr]">
                <div class="flex items-center gap-2 border-b border-line px-3 py-2">
                    <div class="flex gap-1">
                        <button
                            v-for="each in tabs"
                            :key="each.id"
                            :class="['button', { on: tab === each.id }]"
                            @click="tab = each.id"
                        >
                            {{ each.label }}<span class="ml-1 text-dim">{{ each.count }}</span>
                            <span v-if="each.problems" class="ml-1 text-bad">●{{ each.problems }}</span>
                        </button>
                    </div>
                    <div class="grow" />
                    <input
                        v-model="filter"
                        type="search"
                        placeholder="Filter…"
                        class="w-[200px] rounded-md border border-line bg-sunk px-2 py-1 text-ink"
                    />
                    <button :class="['button', { on: showAssets }]" @click="showAssets = !showAssets">
                        Show assets
                    </button>
                    <button :class="['button', { on: paused }]" @click="togglePause">
                        {{ paused ? 'Resume' : 'Pause' }}
                    </button>
                    <button class="button" @click="clear">Clear</button>
                </div>

                <div class="flex min-h-0">
                    <div class="min-w-0 flex-1 overflow-auto font-mono text-xs">
                        <EntryRow
                            v-for="entry in rows"
                            :key="entry.id"
                            :entry="entry"
                            :selected="selected === entry.id"
                            @pick="selected = entry.id"
                        />
                        <div v-if="!rows.length" class="p-10 text-center text-dim">
                            {{ stream === 'live' ? 'Nothing here yet.' : 'Waiting for the app…' }}
                        </div>
                    </div>
                    <EntryDetail v-if="detail" :entry="detail" @close="selected = null" />
                    <PreviewPanel ref="preview" />
                </div>
            </section>
        </main>
    </div>
</template>
