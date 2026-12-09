<script setup lang="ts">
defineProps<{
    laravelVersion: string;
}>();

const framework = 'Laravel Rust';
const docs = 'https://laravel.com/rust/docs';
</script>

<template>
    <div class="flex min-h-screen flex-col items-center justify-center bg-[#FDFDFC] px-6 text-[#1b1b18]">
        <main class="w-full max-w-sm text-center">
            <svg
                class="mx-auto size-16 drop-shadow-lg"
                viewBox="10 10 80 80"
                role="img"
                aria-label="LaraNative"
                xmlns="http://www.w3.org/2000/svg"
            >
                <rect x="10" y="10" width="80" height="80" rx="24" fill="#f53003" />
                <path d="M30 28H43V57H70V70H36A6 6 0 0 1 30 64Z" fill="#fff" />
                <circle cx="63.5" cy="34.5" r="8.6" fill="none" stroke="#fff" stroke-width="3.6" />
                <circle cx="63.5" cy="34.5" r="3.4" fill="#fff" />
            </svg>

            <h1 class="mt-8 text-2xl font-semibold tracking-tight">Let's build something.</h1>
            <p class="mt-2 text-sm text-[#706f6c]">{{ framework }} v{{ laravelVersion }}, on the web and on phones.</p>
            <p class="mt-6 text-sm text-[#706f6c]">
                Start with
                <code class="rounded bg-[#f53003]/8 px-1.5 py-0.5 text-[#1b1b18]">resources/js/pages/Welcome.vue</code>
            </p>

            <nav class="mt-10 flex justify-center gap-6 text-sm font-medium">
                <a
                    :href="docs"
                    target="_blank"
                    class="underline decoration-[#f53003]/40 underline-offset-4 hover:decoration-[#f53003]"
                >
                    {{ framework }} docs
                </a>
                <a
                    href="https://laranative.com"
                    target="_blank"
                    class="underline decoration-[#f53003]/40 underline-offset-4 hover:decoration-[#f53003]"
                >
                    LaraNative
                </a>
            </nav>
        </main>
    </div>
</template>
