import { afterEach, beforeEach, expect, test, vi } from 'vite-plus/test';

type Listener = (event: { detail: Record<string, unknown> }) => void;

const reload = vi.fn();
let listeners: Record<string, Listener[]>;
let page: EventTarget;
let kept: Record<string, string>;

beforeEach(() => {
    vi.useFakeTimers({ now: new Date('2026-12-31T14:00:00Z') });
    vi.resetModules();
    reload.mockClear();
    listeners = {};
    page = new EventTarget();
    kept = {};
    vi.stubGlobal('document', page);
    vi.stubGlobal('window', { location: { href: 'http://localhost:8000/projects?project=2#top', reload } });
    vi.stubGlobal('sessionStorage', {
        getItem: (key: string) => kept[key] ?? null,
        setItem: (key: string, value: string) => (kept[key] = value),
    });
});
afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
});

/** A page just opened, and what it hears: that it asked for `url`, and whether the answer is of another version. */
async function opened() {
    const { newVersion, watchForNewVersion } = await import('./newVersion');
    const router = { on: (name: string, does: Listener) => (listeners[name] ??= []).push(does) };
    watchForNewVersion(router as never);
    return {
        hears: (versionChange = true, url = 'http://localhost:8000/projects?project=2') =>
            listeners.location.forEach((does) => does({ detail: { url: new URL(url), versionChange } })),
        moves: () => listeners.navigate.forEach((does) => does({ detail: {} })),
        types: () => page.dispatchEvent(new Event('input')),
        waits: newVersion.waits,
    };
}

test('an open page loads the new version by itself', async () => {
    const { hears, waits } = await opened();
    hears(false);
    // Whoever goes to another page gets it there.
    hears(true, 'http://localhost:8000/runs');
    expect(reload).not.toHaveBeenCalled();
    hears();
    expect(reload).toHaveBeenCalledOnce();
    expect(waits()).toBe(false);
});

test('it takes nothing away that someone typed', async () => {
    const { hears, moves, types, waits } = await opened();
    types();
    hears();
    expect(reload).not.toHaveBeenCalled();
    expect(waits()).toBe(true);
    // On the next page there is nothing to lose any more.
    moves();
    hears();
    expect(reload).toHaveBeenCalledOnce();
});

test('it does not go on loading where the versions never agree', async () => {
    (await opened()).hears();
    vi.resetModules();
    listeners = {};
    const again = await opened();
    again.hears();
    expect(reload).toHaveBeenCalledOnce();
    expect(again.waits()).toBe(true);
    vi.advanceTimersByTime(5 * 60_000);
    again.hears();
    expect(reload).toHaveBeenCalledTimes(2);
});
