import { describe, expect, test } from 'vite-plus/test';

import type { RunStatus, RunStep, StepState } from '../../types';
import { happens, open, placeOf, saysOf, sceneOf } from './scene';
import { lasts, story } from './story';
import type { Far, Going, Plan, Touched, Wish } from './types';

const keys = ['sealed', 'agent', 'scope', 'verified', 'approved', 'delivered', 'merged'];

/** The steps of a run that is at `key`, or stopped there. */
const steps = (key: string | null, state: StepState = 'current'): RunStep[] => {
    const here = key === null ? keys.length : keys.indexOf(key);
    return keys.map((one, index) => ({
        key: one,
        label: one,
        state: index < here ? 'done' : index === here ? state : 'waiting',
        at: null,
    }));
};

const task = (
    number: number,
    far: Far,
    run: { at?: string | null; status?: RunStatus; stopped?: boolean; left_alone?: boolean } | null = null,
    waits_for: number[] = [],
): Going => ({
    id: number,
    number,
    project: number % 2 === 1 ? 1 : 2,
    title: `Task ${number}`,
    task: 'Build it.',
    waits_for,
    far,
    problem: null,
    run: run && {
        id: 40 + number,
        status: run.status ?? 'running',
        failure: null,
        attempt: 1,
        left_alone: run.left_alone ?? false,
        steps: steps(run.at ?? null, run.stopped ? 'failed' : 'current'),
    },
});

const projects: Touched[] = [
    { id: 1, name: 'Shop', folder: 'shop', code_host: 'local', command: false },
    { id: 2, name: 'App', folder: 'shop-app', code_host: 'github', command: false },
];
const plan: Plan = {
    digest: '',
    wish: 'Ads',
    first: 'A shop makes an ad.',
    missing: [],
    questions: [],
    tasks: [
        { project: 'shop', title: 'Make', what: '', done_when: [], keep: [], builds_on: [], waits_for: [] },
        { project: 'shop-app', title: 'Show', what: '', done_when: [], keep: [], builds_on: [], waits_for: [1] },
    ],
    unchanged: [],
    by_hand: [],
    later: [{ project: 'shop-app', title: 'Count', what: '' }],
};
const reading = (path: string, does: 'reads' | 'searches' = 'reads'): Pick<Wish, 'state' | 'agents'> => ({
    state: 'reading',
    agents: [
        {
            run: 1,
            title: null,
            plans: true,
            since: '',
            steps: [{ does, what: path }],
            read: 1,
            changed: [],
            says: null,
        },
    ],
});

describe('where a task is on the road', () => {
    test.each([
        ['waits for its turn', task(1, 'waits'), 'waits', 'plain'],
        ['couldn’t start', task(1, 'problem'), 'waits', 'bad'],
        ['is queued', task(1, 'open', { at: 'sealed', status: 'queued' }), 'build', 'plain'],
        ['is built', task(1, 'open', { at: 'agent' }), 'build', 'plain'],
        ['waits for their Claude Code', task(1, 'open', { at: 'agent', left_alone: true }), 'build', 'you'],
        ['is checked', task(1, 'open', { at: 'verified' }), 'checks', 'plain'],
        ['failed its checks', task(1, 'stopped', { at: 'verified', stopped: true }), 'checks', 'bad'],
        ['waits for a yes', task(1, 'open', { at: 'approved', status: 'awaiting_approval' }), 'approve', 'you'],
        ['waits for a merge', task(1, 'open', { at: 'merged', status: 'delivered' }), 'after', 'you'],
        ['is handed over', task(1, 'open', { at: null, status: 'delivered' }), 'after', 'you'],
        ['is merged', task(1, 'merged', { at: null, status: 'delivered' }), 'project', 'plain'],
    ])('it %s', (_, going, stop, tone) => {
        expect(placeOf(going)).toEqual({ stop, tone });
    });

    test('one they went on without is on no road', () => {
        expect(placeOf(task(1, 'left_out'))).toBeNull();
        const scene = sceneOf({ state: 'going', agents: [] }, projects, plan, [task(1, 'left_out'), task(2, 'waits')]);
        expect(scene.trucks.map(({ number }) => number)).toEqual([2]);
        expect(scene.lanes.map(({ used }) => used)).toEqual([false, true]);
    });
});

describe('what the road shows', () => {
    test('the agent stands at the project it reads', () => {
        // One folder's name begins like another's.
        expect(sceneOf(reading('shop-app/src/a.ts'), projects, null, []).robot).toBe(1);
        expect(sceneOf(reading('shop/src/a.ts'), projects, null, []).robot).toBe(0);
        expect(sceneOf(reading('shop/**/*.ts', 'searches'), projects, null, []).robot).toBe(0);
        expect(sceneOf(reading('attached/look.html'), projects, null, []).robot).toBe('starts');
        expect(sceneOf({ state: 'reading', agents: [] }, projects, null, []).robot).toBe('starts');
    });

    test('the lanes follow what is corrected', () => {
        const used = (without: number[], added: number[] = []) =>
            sceneOf({ state: 'plan', agents: [] }, projects, plan, [], without, added).lanes.map((lane) => lane.used);
        expect(used([])).toEqual([true, true]);
        expect(used([2])).toEqual([true, false]);
        expect(used([2], [1])).toEqual([true, true]);
    });

    test('the gate of the plan waits for a person, and opens with their yes', () => {
        const at = (state: Wish['state'], tasks: Going[] = []) => {
            const { gate, wish } = sceneOf({ state, agents: [] }, projects, state === 'problem' ? null : plan, tasks);
            return [gate, wish];
        };
        expect(at('problem')).toEqual(['shut', 'wish']);
        expect(at('plan')).toEqual(['you', 'yes']);
        expect(at('going', [task(1, 'open', { at: 'agent' })])).toEqual(['open', null]);
    });
});

describe('in words', () => {
    test('what a task waits for', () => {
        const all = [task(1, 'merged'), task(2, 'open', { at: 'agent' }), task(3, 'left_out')];
        expect(open([1, 2, 3], all)).toEqual([2]);
        expect(saysOf(task(4, 'waits', null, [1, 2, 3]), all)).toBe('Starts once task 2 is merged');
        expect(saysOf(task(4, 'waits', null, [1]), all)).toBe('Starts in a moment');
        expect(saysOf(task(1, 'open', { at: 'merged', status: 'delivered' }), all)).toBe(
            'Approved, and not merged yet',
        );
    });

    test('what a person has to do comes first', () => {
        const yours = task(1, 'open', { at: 'approved', status: 'awaiting_approval' });
        expect(happens([yours, task(2, 'waits')])).toBe('Task 1 waits for you.');
        expect(
            happens([yours, task(2, 'stopped', { at: 'verified', stopped: true }), task(3, 'open', { at: 'agent' })]),
        ).toBe('Task 1 waits for you. Task 2 stopped. Decide how to go on below. Task 3 is on the way.');
        expect(happens([task(1, 'open', { at: 'agent' }), task(2, 'open', { at: 'agent' })])).toBe(
            'Tasks 1 and 2 are on the way.',
        );
        expect(happens([task(1, 'merged'), task(2, 'waits')])).toBe('The next task starts in a moment.');
        expect(happens([task(1, 'merged'), task(2, 'left_out')])).toBe('The task is merged. The wish is done.');
        expect(happens([task(1, 'left_out')])).toBe('You went on without all of its tasks.');
    });
});

test('the example goes on by itself up to each yes, and nothing passes a gate without one', () => {
    for (const fails of [false, true]) {
        const moments = story(fails);
        moments.forEach(({ scene, press }, index) => {
            const next = moments[index + 1]?.scene;
            if (scene.gate === 'you') expect(press).toBe('Yes, start the tasks');
            for (const truck of scene.trucks) {
                if (truck.stop === 'approve') expect(press).toBe('Approve this change');
                const then = next?.trucks.find(({ number }) => number === truck.number);
                if (then?.stop === 'project' && truck.stop !== 'project') expect(truck.stop).toBe('approve');
            }
        });
        expect(moments.at(-1)?.press).toBe('Play it again');
        expect(moments.some(({ scene }) => scene.trucks.some(({ tone }) => tone === 'bad'))).toBe(fails);
        for (const moment of moments) expect(lasts(moment)).toBeLessThan(9000);
    }
});
