import { describe, expect, it } from 'vite-plus/test';

import { type Asked, type Heard, found, isNamesake, isSource, nextStep, told } from './hears';

const shop = { name: 'Shop API', repo: '/Users/mona/code/shop' };

describe('the next step', () => {
    const heard = (state: Asked['state'], more: Partial<Heard> = {}): Heard => ({
        source: 'sentry',
        connected: true,
        problem: null,
        place: 'shop',
        called: null,
        rules: { state, version: null, missing: [], blocked: [] },
        waiting: 0,
        ...more,
    });

    it('is the first thing in the way', () => {
        const all = { connected: false, problem: 'Gone.', place: null };
        for (const state of ['open', 'silent'] as const) {
            expect(nextStep(heard(state, all))).toBe('connect');
            expect(nextStep(heard(state, { ...all, connected: true }))).toBe('reconnect');
            expect(nextStep(heard(state, { place: null }))).toBe('choose');
        }
        expect(nextStep(heard('silent'))).toBe('ask');
        expect(nextStep(heard('waits'))).toBe('approve');
        expect(nextStep(heard('closed'))).toBe('clear');
        expect(nextStep(heard('unread'))).toBe('mend');
        expect(nextStep(heard('open'))).toBe('listens');
    });
});

describe('a place called like the project', () => {
    it('is found by its name, its ID or the repository', () => {
        expect(isNamesake({ id: 'x-1', name: 'shop-api' }, shop)).toBe(true);
        expect(isNamesake({ id: 'shop-api', name: 'Backend' }, shop)).toBe(true);
        expect(isNamesake({ id: 'PT4KHLK', name: 'Shop' }, shop)).toBe(true);
        expect(isNamesake({ id: 'service:shop', name: 'service:shop' }, shop)).toBe(true);
        expect(isNamesake({ id: 'shopping', name: 'Shopping' }, shop)).toBe(false);
        expect(isNamesake({ id: 'env:api', name: 'env:api' }, shop)).toBe(false);
    });

    it('is never one without letters', () => {
        expect(isNamesake({ id: '--', name: '--' }, { name: '!', repo: 'acme/' })).toBe(false);
        expect(isNamesake({ id: 'магазин', name: 'Магазин' }, { name: 'магазин', repo: 'acme/x' })).toBe(true);
    });

    it('comes first, and the rest stays in the order the service has', () => {
        const places = ['admin', 'billing', 'shop', 'website'].map((id) => ({ id, name: id }));
        const ids = (text: string) => found(places, text, shop).map(({ id }) => id);
        expect(ids('')).toEqual(['shop', 'admin', 'billing', 'website']);
        expect(ids('  BILL ')).toEqual(['billing']);
        expect(ids('in b')).toEqual(['billing']);
        expect(ids('nothing')).toEqual([]);
    });
});

it('says the ID of a place only where the name isn’t enough', () => {
    const [shop, old, api, again] = [
        { id: 'shop-api', name: 'Shop API' },
        { id: 'node-3', name: 'Old shop' },
        { id: 'api', name: 'API' },
        { id: 'api-2', name: 'API' },
    ];
    const places = [shop, old, api, again];
    expect(places.map((place) => told(place, places, 'sentry'))).toEqual([null, 'node-3', 'api', 'api-2']);
    // PagerDuty's are codes, so they only tell two of one name apart.
    expect(places.map((place) => told(place, places, 'pagerduty'))).toEqual([null, null, 'api', 'api-2']);
});

it('only knows the services that say what goes wrong', () => {
    expect(['sentry', 'pagerduty', 'datadog'].every(isSource)).toBe(true);
    expect(isSource('jira')).toBe(false);
    expect(isSource('toString')).toBe(false);
    expect(isSource(null)).toBe(false);
});
