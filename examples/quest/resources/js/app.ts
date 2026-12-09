import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/vue3';

void createInertiaApp({
    serverHead: true,
    progress: {
        color: '#7c3aed',
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
