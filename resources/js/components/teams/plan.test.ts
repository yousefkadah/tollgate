import { describe, expect, it } from 'vite-plus/test';

import type { Team, TeamPart, TestsAlone } from '../../types';
import { counted, ending, proofs, stepsOf, verdict, without } from './plan';

const part = (title: string, step: number, state: TeamPart['state'] = 'later'): TeamPart => ({
    title,
    task: title,
    paths: [`${title}/**`],
    step,
    state,
    run: null,
    since: null,
    until: null,
    files: null,
    said: null,
    failure: null,
    spent_cents: null,
});

const team = (parts: TeamPart[] | null, more: Partial<Team> = {}): Team => ({
    led: true,
    tests: null,
    see_first: true,
    plan: parts && { summary: '', parts },
    failure: null,
    changed: false,
    started_at: null,
    started_by: null,
    joined_steps: 0,
    most: 4,
    can_start: true,
    spent_cents: 0,
    plan_tokens: 0,
    ...more,
});

const plan = [part('api', 1), part('docs', 2), part('ui', 1)];

describe('how a team ended', () => {
    const failing = team([part('api', 1, 'stopped'), part('ui', 1, 'failed')]);

    it('names the part that stopped the others', () => {
        expect(ending({ status: 'failed' }, failing)).toContain('“ui” didn’t work out, so the team stopped');
    });

    it('tells a change that didn’t pass from one that was never made', () => {
        const made = [part('api', 1, 'done'), part('docs', 2, 'done')];
        expect(ending({ status: 'failed' }, team(made, { joined_steps: 2 }))).toContain('didn’t pass');
        expect(ending({ status: 'failed' }, team(made, { joined_steps: 1 }))).toContain('before its parts');
        expect(ending({ status: 'failed' }, team(null))).toContain('before there was a plan');
    });

    it('says nothing while the team goes on', () => {
        for (const status of ['queued', 'running', 'awaiting_plan', 'awaiting_approval', 'approved'] as const) {
            expect(ending({ status }, failing), status).toBeNull();
        }
    });
});

describe('a team’s plan', () => {
    it('groups the parts that work at the same time', () => {
        expect(stepsOf(plan)).toEqual([[0, 2], [1]]);
    });

    it('counts the steps again when a part goes', () => {
        expect(without(plan, 0).map((one) => one.step)).toEqual([2, 1]);
        expect(without([part('api', 1), part('docs', 2)], 0).map((one) => one.step)).toEqual([1]);
        expect(counted([part('a', 3), part('b', 7)]).map((one) => one.step)).toEqual([1, 2]);
    });
});

it('never calls a test writer and a coder a team', () => {
    const pair = [{ ...part('The tests', 1, 'done'), tests: true }, part('The code', 2, 'failed')];
    for (const status of ['failed', 'stopped', 'declined', 'sent_back', 'rejected'] as const) {
        expect(ending({ status }, team(pair, { led: false })), status).not.toMatch(/team/i);
    }
});

describe('what the tests prove', () => {
    const alone = (state: TestsAlone['state'], checks: string[] = []): TestsAlone => ({
        state,
        checks,
        reason: null,
        run: 2,
    });
    const report = (passed: boolean) => ({ checks: [{ name: 'unit', passed }] });
    const says = (tests: TestsAlone, whole: ReturnType<typeof report> | null) => verdict(tests, proofs(tests, whole));

    it('is something only once what failed without the code passes with it', () => {
        const asks = alone('asks', ['unit']);
        expect(says(asks, null).tone).toBe('now');
        expect(says(asks, report(false)).tone).toBe('warn');
        expect(says(asks, report(true))).toMatchObject({ tone: 'good', title: 'The tests prove something' });
        // A check the whole change was never held to says nothing about it.
        expect(says(alone('asks', ['unit', 'gone']), report(true)).tone).toBe('now');
    });

    it('is nothing when they passed before there was any code', () => {
        expect(says(alone('nothing'), report(true))).toMatchObject({ tone: 'warn' });
        expect(says(alone('nothing'), report(true)).title).toContain('prove nothing');
        for (const state of ['none', 'unclear', 'untried'] as const) {
            expect(says(alone(state), report(true)).tone, state).toBe('warn');
        }
    });
});
