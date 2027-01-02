import { afterEach, beforeEach, expect, test, vi } from 'vite-plus/test';

import { keptFor } from './kept';

const stored = new Map<string, string>();

beforeEach(() => vi.stubGlobal('sessionStorage', { getItem: (key: string) => stored.get(key) ?? null }));
afterEach(() => {
    stored.clear();
    vi.unstubAllGlobals();
});

test('corrections belong to the plan they were made on', () => {
    stored.set('tollgate:wish:3', JSON.stringify({ of: 'noon', answers: ['', 'Both'], without: [2] }));
    expect(keptFor(3, 'noon')).toEqual({ answers: ['', 'Both'], without: [2], added: [], note: null });
    expect(keptFor(3, 'later')).toBeNull();
    expect(keptFor(4, 'noon')).toBeNull();
});

test('a browser that keeps nothing starts anew', () => {
    stored.set('tollgate:wish:3', '{broken');
    expect(keptFor(3, 'noon')).toBeNull();
    vi.stubGlobal('sessionStorage', {
        getItem: () => {
            throw new Error('not allowed');
        },
    });
    expect(keptFor(3, 'noon')).toBeNull();
});
