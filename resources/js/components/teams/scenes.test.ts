import { describe, expect, it } from 'vite-plus/test';

import type { RunStep, StepState, Team, TeamPart } from '../../types';
import { counted, during, ending, reached, says, scenesOf, standing, stepsOf, without } from './scenes';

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

/** A build run's steps, done up to `key`, which is `state`. */
const steps = (key: string, state: StepState): RunStep[] => {
    const keys = ['sealed', 'plan', 'agent', 'scope', 'verified', 'approved', 'delivered'];
    return keys.map((one, index) => ({
        key: one,
        label: one,
        state: index < keys.indexOf(key) ? 'done' : one === key ? state : 'waiting',
        at: null,
    }));
};

const plan = [part('api', 1), part('docs', 2), part('ui', 1)];

it('is with the lead until there is a plan', () => {
    const drawn = standing({ status: 'running' }, team(null), steps('plan', 'current'));
    expect(scenesOf([])[reached(drawn, [])]).toEqual({ at: 'lead' });
});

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

describe('a team’s picture', () => {
    it('groups the parts that work at the same time', () => {
        expect(stepsOf(plan)).toEqual([[0, 2], [1]]);
        expect(scenesOf(plan).map((scene) => scene.at)).toEqual([
            'lead',
            'plan',
            'step',
            'step',
            'join',
            'checks',
            'person',
        ]);
    });

    it('plays one scene after the other', () => {
        const drawn = scenesOf(plan).map((scene) => during(scene, plan));
        expect(drawn[1]).toMatchObject({ lead: 'done', plan: 'you', parts: ['later', 'later', 'later'] });
        expect(drawn[2].parts).toEqual(['working', 'later', 'working']);
        expect(drawn[3].parts).toEqual(['done', 'working', 'done']);
        expect(drawn[3].joins).toEqual(['done', 'idle']);
        expect(drawn[4]).toMatchObject({ joins: ['done', 'now'], checks: 'idle' });
        expect(drawn[6]).toMatchObject({ joins: ['done', 'done'], checks: 'done', person: 'you' });
        drawn.forEach((one, index) => expect(reached(one, plan)).toBe(index));
    });

    it('shows a run where it stands', () => {
        const planning = standing({ status: 'running' }, team(null), steps('plan', 'current'));
        expect(planning).toMatchObject({ lead: 'now', plan: 'idle', parts: [] });

        const waits = standing({ status: 'awaiting_plan' }, team(plan), steps('plan', 'current'));
        expect(waits).toMatchObject({ lead: 'done', plan: 'you', checks: 'idle' });

        const second = [part('api', 1, 'done'), part('docs', 2, 'working'), part('ui', 1, 'done')];
        const working = standing({ status: 'running' }, team(second, { joined_steps: 1 }), steps('agent', 'current'));
        expect(working).toMatchObject({ plan: 'done', joins: ['done', 'idle'] });
        expect(reached(working, second)).toBe(3);

        const all = plan.map((one) => ({ ...one, state: 'done' as const }));
        const approval = standing(
            { status: 'awaiting_approval' },
            team(all, { joined_steps: 2 }),
            steps('approved', 'current'),
        );
        expect(approval).toMatchObject({ joins: ['done', 'done'], checks: 'done', person: 'you' });
    });

    it('shows where a team stopped', () => {
        const none = standing(
            { status: 'awaiting_plan' },
            team(null, { failure: 'No plan.' }),
            steps('plan', 'current'),
        );
        expect(none).toMatchObject({ lead: 'done', plan: 'you' });
        const lead = standing({ status: 'failed' }, team(null), steps('plan', 'failed'));
        expect(lead).toMatchObject({ lead: 'bad', plan: 'idle' });
        const all = plan.map((one) => ({ ...one, state: 'done' as const }));
        const gate = standing({ status: 'rejected' }, team(all, { joined_steps: 2 }), steps('scope', 'failed'));
        expect(gate).toMatchObject({ joins: ['done', 'bad'], checks: 'idle', person: 'idle' });
    });

    it('says how many agents work at once', () => {
        const asked = { see_first: true, delivers: true };
        expect(says({ at: 'step', step: 0 }, plan, asked)).toContain('2 agents work at the same time');
        expect(says({ at: 'step', step: 1 }, plan, asked)).toContain('One agent works');
    });

    it('counts the steps again when a part goes', () => {
        expect(without(plan, 0).map((one) => one.step)).toEqual([2, 1]);
        expect(without([part('api', 1), part('docs', 2)], 0).map((one) => one.step)).toEqual([1]);
        expect(counted([part('a', 3), part('b', 7)]).map((one) => one.step)).toEqual([1, 2]);
    });
});
