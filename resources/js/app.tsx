import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';

import { begin, watchPresses } from './components/busy';
import { introduce } from './components/integrations/known';
import { watchForNewVersion } from './components/newVersion';

void createInertiaApp({
    serverHead: true,
    title: (title) => (title ? `${title} · Tollgate` : 'Tollgate'),
    progress: {
        color: '#7692FF',
    },
    withApp: (app, { page }) => {
        introduce(page.props.own_system);
        return app;
    },
    defaults: {
        // A form that wasn't accepted stays where it is, so what was wrong with it is in sight.
        visitOptions: (_href, options) => ({ ...options, preserveScroll: options.preserveScroll ?? 'errors' }),
    },
});

if (typeof document !== 'undefined') {
    const working = new Map<string, () => void>();
    watchPresses();
    watchForNewVersion(router);
    // It isn't there before someone signs in.
    router.on('beforeUpdate', ({ detail: { page } }) => introduce(page.props.own_system));
    router.on('start', ({ detail: { visit } }) => {
        if (!visit.prefetch) working.set(visit.id, begin());
    });
    router.on('error', () => {
        // Once the page shows it. A long form's first mistake may be above or below the screen.
        requestAnimationFrame(() => {
            document.querySelector('[aria-invalid="true"]')?.scrollIntoView({ block: 'nearest' });
        });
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
