import type { router as Router } from '@inertiajs/react';

/** When a page last loaded itself again for a new version. */
const LOADED = 'tollgate.new-version';
/** How long after that it asks first: a server that never agrees would have it load without an end. */
const PAUSE_MS = 60_000;

let typed = false;
let waiting = false;
const listeners = new Set<() => void>();

const withoutHash = (address: string | URL) => String(address).split('#')[0];

/** Whether a new version waits for the person to load it, because they would lose what they typed. */
export const newVersion = {
    waits: () => waiting,
    subscribe: (listener: () => void) => {
        listeners.add(listener);
        return () => void listeners.delete(listener);
    },
    load: () => {
        sessionStorage.setItem(LOADED, String(Date.now()));
        window.location.reload();
    },
};

/**
 * Has an open page load itself again once Tollgate was updated. A page that asks for news by itself
 * is refused them from then on, and would show what was true before the update for ever.
 */
export function watchForNewVersion(router: typeof Router) {
    document.addEventListener('input', () => (typed = true), true);
    router.on('navigate', () => {
        typed = false;
    });
    router.on('location', ({ detail: { url, versionChange } }) => {
        // Whoever goes to another page gets the new version there.
        if (!versionChange || withoutHash(url) !== withoutHash(window.location.href)) return;
        const loaded = Number(sessionStorage.getItem(LOADED) ?? 0);
        if (!typed && Date.now() - loaded > PAUSE_MS) {
            newVersion.load();
            return;
        }
        waiting = true;
        listeners.forEach((listener) => listener());
    });
}
