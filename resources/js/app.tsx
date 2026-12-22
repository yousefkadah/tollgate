import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import { begin, watchPresses } from './components/busy';

void createInertiaApp({
    serverHead: true,
    title: (title) => (title ? `${title} · Tollgate` : 'Tollgate'),
    progress: {
        color: '#7692FF',
    },
});

if (typeof document !== 'undefined') {
    const working = new Map<string, () => void>();
    watchPresses();
    router.on('start', ({ detail: { visit } }) => {
        if (!visit.prefetch) working.set(visit.id, begin());
    });
    router.on('finish', ({ detail: { visit } }) => {
        working.get(visit.id)?.();
        working.delete(visit.id);
    });
}

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
