import { afterEach, beforeEach, expect, test, vi } from 'vite-plus/test';

import { type Taken, begun, isBeside, keep, takeIn, takeOut } from './begun';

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

const ticket = (reference: string, words: string): Taken => ({
    provider: 'jira',
    reference,
    url: `https://jira.example/browse/${reference}`,
    title: words,
    author: null,
    hidden: [],
    acceptance_criteria: [],
    digest: words,
    project_id: 1,
    words,
});
const fees = ticket('ENG-1', 'Fees are doubled.');
const list = ticket('ENG-2', 'The list jumps.');

test('the words of a ticket take the place of nothing, or of another ticket’s', () => {
    const first = takeIn({ words: '  ', taken: null }, fees);
    expect(first).toEqual({ words: fees.words, taken: fees });
    expect(takeIn(first, list)).toEqual({ words: list.words, taken: list });
    expect(takeIn(first, null)).toBe(first);
});

test('they never take the place of what someone wrote', () => {
    const own = { words: 'Ads in a window.', taken: null };
    expect(takeIn(own, fees)).toBe(own);
    expect(isBeside(own, fees)).toBe(true);
    const changed = { words: 'Fees are doubled, but only at night.', taken: fees };
    expect(takeIn(changed, list)).toBe(changed);
    // The same ticket once more changes nothing.
    expect(takeIn(changed, fees)).toBe(changed);
    expect(isBeside(changed, fees)).toBe(false);
});

test('without its ticket a wish keeps what someone wrote', () => {
    expect(takeOut({ words: fees.words, taken: fees })).toEqual({ words: '', taken: null });
    expect(takeOut({ words: 'Only at night.', taken: fees })).toEqual({ words: 'Only at night.', taken: null });
});

test('a wish someone began is there again after another page', () => {
    const wish = { words: 'Ads.', taken: fees, organization: 1, picked: [2], place: null, files: ['look.html'] };
    keep(wish);
    expect(begun()).toEqual(wish);
    keep({ ...wish, words: '', taken: null, picked: null, files: [] });
    expect(begun()).toBeNull();
    stored.set('tollgate:new-wish', '{broken');
    expect(begun()).toBeNull();
});
