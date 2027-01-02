import { afterEach, beforeEach, expect, test, vi } from 'vite-plus/test';

import { arrive, leave, leftFrom } from './comingBack';

const stored = new Map<string, string>();

beforeEach(() =>
    vi.stubGlobal('sessionStorage', {
        getItem: (key: string) => stored.get(key) ?? null,
        setItem: (key: string, value: string) => stored.set(key, value),
        removeItem: (key: string) => stored.delete(key),
    }),
);
afterEach(() => {
    stored.clear();
    vi.unstubAllGlobals();
});

const wish = { provider: 'jira', path: '/wishes?provider=jira', to: 'your wish' } as const;

test('whoever left to connect a tracker goes back to where they were', () => {
    expect(leftFrom()).toBeNull();
    leave(wish);
    expect(leftFrom()).toEqual(wish);
    // A day later they came for something else.
    expect(leftFrom(Date.now() + 2 * 60 * 60 * 1000)).toBeNull();
    arrive();
    expect(leftFrom()).toBeNull();
});

test('nobody is led to another site', () => {
    for (const path of ['//evil.example', 'https://evil.example', '/\\evil.example', '']) {
        leave({ ...wish, path });
        expect(leftFrom()).toBeNull();
    }
});

test('a browser that keeps nothing breaks nothing', () => {
    vi.stubGlobal('sessionStorage', undefined);
    leave(wish);
    expect(leftFrom()).toBeNull();
    arrive();
});
