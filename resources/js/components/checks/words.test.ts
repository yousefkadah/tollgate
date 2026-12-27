import { describe, expect, it } from 'vite-plus/test';

import { type CheckSoFar, type Checking, headline, isFresh, left, onBattery, shares, time } from './words';

const check = (name: string, state: CheckSoFar['state'], more: Partial<CheckSoFar> = {}): CheckSoFar => ({
    name,
    state,
    seconds: state === 'waiting' ? null : 30,
    usually_seconds: 60,
    late: false,
    ...more,
});

const checking = (checks: CheckSoFar[], more: Partial<Checking> = {}): Checking => ({
    checks,
    done: checks.filter(({ state }) => state === 'passed' || state === 'failed').length,
    left_seconds: 90,
    silent_seconds: null,
    asleep_seconds: 0,
    worker: null,
    ...more,
});

const midway = [check('build', 'passed'), check('lint', 'running'), check('tests', 'waiting')];

describe('how far the checks are', () => {
    it('says which one runs and about how long is left', () => {
        expect(headline(checking(midway))).toBe('Check 2 of 3 runs');
        expect(left(checking(midway))).toBe('About 2 min left');
        expect(left(checking(midway, { left_seconds: 10 }))).toBe('Any moment now');
        expect(headline(checking([check('tests', 'running')]))).toBe('Your check runs');
        expect(headline(checking([check('tests', 'waiting')]))).toBe('The checks are getting ready');
    });

    it('guesses nothing it can’t know', () => {
        const fresh = (state: CheckSoFar['state']) => check('tests', state, { usually_seconds: null });
        expect(left(checking([fresh('running')], { left_seconds: null }))).toBe('No estimate yet');
        expect(isFresh(checking([fresh('passed'), check('lint', 'running')]))).toBe(false);
        expect(left(checking([check('lint', 'running'), fresh('waiting')], { left_seconds: null }))).toBe(
            'No estimate yet',
        );
        const late = check('tests', 'running', { seconds: 400, late: true });
        expect(left(checking([late], { left_seconds: null }))).toBe('Longer than usual');
    });

    it('never calls checks running that nobody hears from', () => {
        const still = checking(midway, { silent_seconds: 600 });
        expect(headline(still)).toBe('The checks stand still');
        expect(left(still)).toBe('Nothing heard for 10 min');
    });

    it('names the worker that has them, and says when none does', () => {
        const waiting = [check('build', 'waiting'), check('tests', 'waiting')];
        const taken = checking(waiting, { worker: { name: 'build-1', seconds: 90 } });
        expect(headline(taken)).toBe('build-1 runs the checks');
        const open = checking(waiting, { worker: { name: null, seconds: null }, left_seconds: null });
        expect([headline(open), left(open)]).toEqual(['The checks wait for a worker', 'Not started yet']);
    });

    it('puts the time beside each', () => {
        expect(time(check('build', 'passed'))).toBe('Passed in 30 s');
        expect(time(check('build', 'failed', { seconds: 200 }))).toBe('Failed after 3 min');
        expect(time(check('lint', 'running'))).toBe('30 s, usually 60 s');
        expect(time(check('lint', 'running', { usually_seconds: null }))).toBe('30 s so far');
        expect(time(check('tests', 'waiting'))).toBe('Usually 60 s');
        expect(time(check('tests', 'waiting', { usually_seconds: null }))).toBe('Not yet');
    });

    it('gives a long check a long part of the bar, never full before it is done', () => {
        const parts = shares(
            checking([
                check('build', 'passed', { usually_seconds: 60 }),
                check('lint', 'running', { usually_seconds: 120, seconds: 60 }),
                check('tests', 'waiting', { usually_seconds: 60 }),
            ]),
        );
        expect(parts).toEqual([
            { of: 0.25, done: 1 },
            { of: 0.5, done: 0.5 },
            { of: 0.25, done: 0 },
        ]);
        expect(shares(checking([check('tests', 'running', { seconds: 500 })]))[0].done).toBe(0.95);
        // One without a time makes them all the same length.
        expect(
            shares(checking([check('a', 'passed'), check('b', 'waiting', { usually_seconds: null })])).map(
                ({ of }) => of,
            ),
        ).toEqual([0.5, 0.5]);
        // A worker's time is spread over them in their order.
        const worker = checking([check('a', 'waiting'), check('b', 'waiting')], {
            worker: { name: 'build-1', seconds: 90 },
        });
        expect(shares(worker).map(({ done }) => done)).toEqual([1, 0.5]);
    });
});

describe('a Mac on its battery', () => {
    it('is told to be plugged in, and now when little is left', () => {
        expect(onBattery(49, 'the checks stop')).toContain('at 49%');
        expect(onBattery(49, 'the checks stop')).not.toContain('stop');
        expect(onBattery(15, 'the checks stop')).toBe(
            'Plug this Mac in. Its battery is at 15%, and the checks stop if it runs out.',
        );
    });
});
