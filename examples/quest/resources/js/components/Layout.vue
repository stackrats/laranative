<script setup lang="ts">
import { Head, Link } from '@inertiajs/vue3';
import { useShared } from '@/lib/quest';

defineProps<{
    title: string;
    back?: string;
    backLabel?: string;
}>();

const { status } = useShared();
</script>

<template>
    <Head :title="title" />
    <div class="min-h-screen pt-[env(safe-area-inset-top)] pb-[calc(env(safe-area-inset-bottom)+2rem)]">
        <main class="mx-auto flex max-w-xl flex-col gap-5 px-5 pt-5">
            <header class="flex items-center justify-between gap-3">
                <Link
                    v-if="back"
                    :href="back"
                    class="no-print -ml-2 flex items-center gap-1 rounded-full px-2 py-1 text-sm font-semibold text-grape active:bg-grape/10"
                >
                    <svg viewBox="0 0 24 24" class="size-5" fill="none" stroke="currentColor" stroke-width="2.5">
                        <path d="m15 18-6-6 6-6" stroke-linecap="round" stroke-linejoin="round" />
                    </svg>
                    {{ backLabel ?? 'Back' }}
                </Link>
                <span v-else class="flex items-center gap-2 text-lg font-black tracking-tight text-grape">
                    <svg viewBox="0 0 32 32" class="size-7" aria-hidden="true">
                        <circle cx="16" cy="16" r="15" class="fill-grape" />
                        <path
                            d="M16 7l2.6 5.6 6.1.7-4.5 4.2 1.2 6L16 20.6 10.6 23.5l1.2-6-4.5-4.2 6.1-.7z"
                            class="fill-sun"
                        />
                    </svg>
                    Quest
                </span>
                <slot name="actions" />
            </header>

            <Transition
                enter-from-class="-translate-y-2 opacity-0"
                enter-active-class="transition duration-300"
                leave-to-class="opacity-0"
                leave-active-class="transition duration-200"
            >
                <p
                    v-if="status"
                    :key="status"
                    role="status"
                    class="no-print rounded-2xl bg-ink px-4 py-3 text-sm font-semibold text-white"
                >
                    {{ status }}
                </p>
            </Transition>

            <slot />
        </main>
    </div>
</template>
