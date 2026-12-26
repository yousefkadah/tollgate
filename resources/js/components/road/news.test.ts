import { describe, expect, it } from 'vite-plus/test';

import { newsSince, readSeen, seenNow, stoodAt } from './news';
import type { RoadRun, Station } from './runs';

const noon = new Date('2026-12-25T12:00:00Z').getTime();
const run = (id: number, station: Station, more: Partial<RoadRun> = {}): RoadRun => ({
    id,
    title: `Run ${id}`,
    project: 1,
    agent: 'claude-code',
    attempt: 1,
    status: 'running',
    station,
    says: '',
    since: '2026-12-25T13:00:00Z',
    yours: false,
    files: null,
    usually: null,
    left: null,
    stopped: null,
    delivered: null,
    ...more,
});
const out = (outcome: 'merged' | 'closed' | null) => ({ provider: 'github', url: null, number: 3, outcome }) as const;
const told = (before: RoadRun[], now: RoadRun[]) =>
    newsSince(seenNow(before, noon), now).map(({ run: { id }, says }) => [id, says]);

describe('since you last looked', () => {
    it('says what happened, and what waits for you first', () => {
        const before = [run(1, 'sandbox'), run(2, 'host', { delivered: out(null) }), run(3, 'checks'), run(4, 'gate')];
        const now = [
            run(1, 'gate', { yours: true }),
            run(2, 'host', { delivered: out('merged') }),
            run(3, 'back'),
            run(4, 'host', { delivered: out(null) }),
        ];
        expect(told(before, now)).toEqual([
            [1, 'waits for you'],
            [3, 'was turned back'],
            [2, 'was merged'],
            [4, 'was delivered'],
        ]);
    });

    it('is quiet about what is the same, or only goes on', () => {
        expect(told([run(1, 'gate', { yours: true })], [run(1, 'gate', { yours: true })])).toEqual([]);
        expect(told([run(1, 'sandbox')], [run(1, 'checks')])).toEqual([]);
        expect(told([], [run(5, 'gate')])).toEqual([]);
    });

    it('tells of a run that began and ended meanwhile, and not of one that only came into view', () => {
        expect(told([], [run(6, 'back')])).toEqual([[6, 'was turned back']]);
        expect(told([], [run(6, 'back', { since: '2026-12-20T10:00:00Z' })])).toEqual([]);
    });

    it('has nothing to say the first time', () => {
        expect(newsSince(null, [run(1, 'gate', { yours: true })])).toEqual([]);
        for (const kept of [null, '', '{', 'null', '7', '{"at":1}', '{"at":"x","runs":{}}'])
            expect(readSeen(kept)).toBeNull();
        const seen = seenNow([run(1, 'gate')], noon);
        expect(readSeen(JSON.stringify(seen))).toEqual(seen);
    });

    it('forgets a run it kept at a station that is not on the road', () => {
        const runs = { 1: { station: 'gate', outcome: null }, 2: { station: 'ferry', outcome: null }, 3: null };
        expect(readSeen(JSON.stringify({ at: noon, runs }))).toEqual(seenNow([run(1, 'gate')], noon));
    });
});

describe('a truck that went on meanwhile', () => {
    it('starts from where it was seen last', () => {
        const spot = { key: 'sandbox:0', x: 1, z: 2, turn: 0, leaves: 'backwards' } as const;
        const seen = seenNow([run(1, 'sandbox'), run(2, 'gate')], noon);
        const at = (station: Station) => (station === 'sandbox' ? [spot] : []);
        expect(stoodAt(seen, run(1, 'gate'), at)).toBe(spot);
        expect(stoodAt(seen, run(2, 'gate'), at)).toBeNull();
        expect(stoodAt(seen, run(3, 'gate'), at)).toBeNull();
    });
});
