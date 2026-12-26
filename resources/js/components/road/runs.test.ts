import { describe, expect, it } from 'vite-plus/test';

import type { PlacedRun, StoppedRun, SystemMapData } from '../map/system';
import { type DeliveredRun, type RoadRun, lasting, pace, runsOf, tryAgain } from './runs';

const placed = (id: number, at: PlacedRun['at'], more: Partial<PlacedRun> = {}): PlacedRun => ({
    id,
    title: `Run ${id}`,
    project: 'Shop',
    project_id: 1,
    agent: 'claude-code',
    attempt: 1,
    status: 'running',
    at,
    since: '2026-12-25T10:00:00Z',
    unopened: false,
    files: null,
    usually: null,
    checks: null,
    ...more,
});
const stopped = (id: number, more: Partial<StoppedRun> = {}): StoppedRun => ({
    id,
    title: `Run ${id}`,
    project_id: 1,
    agent: 'codex',
    attempt: 1,
    status: 'rejected',
    why: '.env is protected',
    at: '2026-12-25T09:00:00Z',
    ticket: null,
    again: true,
    ...more,
});
const delivered = (id: number, more: Partial<DeliveredRun> = {}): DeliveredRun => ({
    id,
    title: `Run ${id}`,
    project_id: 1,
    agent: 'claude-code',
    attempt: 1,
    status: 'delivered',
    at: '2026-12-25T08:00:00Z',
    provider: 'github',
    url: 'https://github.test/acme/shop/pull/3',
    number: 3,
    outcome: null,
    ...more,
});
const map = (runs: PlacedRun[], back: StoppedRun[] = []): SystemMapData => ({
    sources: [],
    hosts: ['github'],
    agents: [],
    proposals: 0,
    autopilot: { starts: false, retries: false },
    runs,
    stopped: back,
});

describe('the runs on the road', () => {
    it('stand where their step is', () => {
        const steps: [PlacedRun['at'], RoadRun['station']][] = [
            ['sealed', 'project'],
            ['agent', 'sandbox'],
            ['scope', 'rules'],
            ['verified', 'checks'],
            ['reviewers', 'checks'],
            ['approved', 'gate'],
            ['delivered', 'bridge'],
            ['merged', 'host'],
        ];
        const runs = runsOf(map(steps.map(([at], index) => placed(index + 1, at))), [], []);
        expect(runs.map((run) => run.station)).toEqual(steps.map(([, station]) => station));
    });

    it('are there once, with what became of them', () => {
        const runs = runsOf(
            map([placed(1, 'merged', { status: 'delivered' })], [stopped(2)]),
            [delivered(1), delivered(3, { outcome: 'merged' })],
            [],
        );
        expect(runs.map((run) => run.id)).toEqual([1, 2, 3]);
        expect(runs[0].delivered?.number).toBe(3);
        expect(runs[1]).toMatchObject({ station: 'back', says: 'Broke a rule', stopped: { why: '.env is protected' } });
        expect(runs[2]).toMatchObject({ station: 'host', says: 'Merged' });
    });

    it('leave once only their look back is to come', () => {
        expect(runsOf(map([placed(1, 'audit')]), [], [])).toEqual([]);
    });

    it('are yours only when something about them waits for you', () => {
        const at = map([
            placed(1, 'approved', { status: 'awaiting_approval' }),
            placed(2, 'approved', { status: 'awaiting_approval' }),
        ]);
        // The proposal has the number of a run and is none.
        const runs = runsOf(
            at,
            [],
            [
                { kind: 'change', id: 1 },
                { kind: 'proposal', id: 2 },
            ],
        );
        expect(runs.map((run) => run.yours)).toEqual([true, false]);
        expect(runs[0].says).toBe('Waits for you');
    });
});

describe('trying again', () => {
    const [run] = runsOf(map([], [stopped(7)]), [], []);

    it('writes the same task again', () => {
        expect(tryAgain(run)).toBe('/runs/create?project_id=1&again=7');
    });

    it('reads a ticket again as it is now', () => {
        const ticket = { provider: 'github', reference: 'acme/shop#7' } as const;
        const [from] = runsOf(map([], [stopped(7, { ticket })]), [], []);
        expect(tryAgain(from)).toBe('/runs/create?project_id=1&again=7&provider=github&reference=acme%2Fshop%237');
    });

    it('is offered only where it can be done', () => {
        expect(tryAgain(runsOf(map([], [stopped(7, { again: false })]), [], [])[0])).toBeNull();
        expect(tryAgain(runsOf(map([placed(1, 'agent')]), [], [])[0])).toBeNull();
    });
});

describe('how long it takes', () => {
    const now = new Date('2026-12-25T10:20:00Z').getTime();
    const since = (minutes: number) => new Date(now - minutes * 60_000).toISOString();

    it('is said in the fewest words', () => {
        expect([20, 60, 240, 3600, 7800, 90_000, 260_000].map(lasting)).toEqual([
            'less than a minute',
            '1 min',
            '4 min',
            '1 h',
            '2 h 10 min',
            '1 day',
            '3 days',
        ]);
    });

    it('is slow only well past what is usual', () => {
        const after = (minutes: number, usually: number | null) =>
            pace({ since: since(minutes), usually, left: null }, now);
        expect(after(9, 300)).toEqual({ says: '9 min, usually 5 min', slow: false });
        expect(after(11, 300).slow).toBe(true);
        // A step of seconds isn't slow because it took a minute.
        expect(after(1, 5).slow).toBe(false);
        expect(after(500, null)).toEqual({ says: '8 h 20 min', slow: false });
    });

    it('is what is left, once the checks say so', () => {
        const checks = { done: 1, of: 3, now: 'tests', left_seconds: 420 };
        const [run] = runsOf(map([placed(1, 'verified', { checks, usually: 60 })]), [], []);
        expect(run.says).toBe('Check 2 of 3 runs');
        // A computer that slept made them late. They still take only this long.
        expect(pace({ ...run, since: since(200) }, now)).toEqual({ says: 'about 7 min left', slow: false });
        expect(pace({ ...run, left: 5 }, now).says).toBe('any moment now');

        const onWorker = placed(2, 'verified', { checks: { ...checks, done: 0, now: null, left_seconds: null } });
        const [other] = runsOf(map([onWorker]), [], []);
        expect([other.says, other.left]).toEqual(['Checks are running', null]);
    });
});
