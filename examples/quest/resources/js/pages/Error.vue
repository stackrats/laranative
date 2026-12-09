<script setup lang="ts">
import { Link } from '@inertiajs/vue3';
import Layout from '@/components/Layout.vue';

defineProps<{
    error: {
        status: number;
        message: string;
    };
}>();
</script>

<template>
    <Layout title="Lost?">
        <section class="flex flex-col items-center gap-3 py-16 text-center">
            <span class="text-6xl font-black text-grape">{{ error.status }}</span>
            <p class="text-lg font-semibold">{{ error.status === 404 ? 'This trail goes nowhere.' : error.message }}</p>
            <Link href="/" class="rounded-2xl bg-ink px-5 py-3 font-bold text-white">Back to the start</Link>
        </section>
    </Layout>
</template>
