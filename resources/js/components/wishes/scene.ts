import { whereItIs } from '../progress';
import { lookedFor } from '../ownComputer/words';
import type { Stop } from './road';
import type { Going, Plan, Touched, Wish } from './types';

/** What a truck is doing where it stands: it goes on by itself, waits for a person, or stopped. */
export type Tone = 'plain' | 'you' | 'bad';

export interface Truck {
    /** The number of its task. */
    number: number;
    /** The lane it drives on, by its index. */
    lane: number;
    stop: Stop;
    tone: Tone;
}

export interface Lane {
    /** The ID of its project, which its color goes by. */
    project: number;
    name: string;
    /** Whether the wish changes something there. Everything may be changed until an agent has read it. */
    used: boolean;
}

/** What the road shows. */
export interface Scene {
    lanes: Lane[];
    trucks: Truck[];
    /** Where the wish itself is. It is gone once its tasks are on the road. */
    wish: 'wish' | 'yes' | null;
    /** The gate for the plan. */
    gate: 'shut' | 'you' | 'open';
    /** Where the agent that reads is: at a project, or still on its way. */
    robot: number | 'starts' | null;
}

/** How far a started task is, as a place on the road. Null for one its person went on without. */
export function placeOf({ far, run }: Pick<Going, 'far' | 'run'>): Pick<Truck, 'stop' | 'tone'> | null {
    switch (far) {
        case 'left_out':
            return null;
        case 'waits':
            return { stop: 'waits', tone: 'plain' };
        case 'problem':
            return { stop: 'waits', tone: 'bad' };
        case 'merged':
            return { stop: 'project', tone: 'plain' };
        case 'stopped':
        case 'open': {
            const step = run?.steps.find(({ state }) => state === (far === 'open' ? 'current' : 'failed'))?.key;
            const stop: Stop =
                step === undefined
                    ? 'after'
                    : step === 'approved'
                      ? 'approve'
                      : ['scope', 'verified'].includes(step)
                        ? 'checks'
                        : ['delivered', 'merged', 'finished'].includes(step)
                          ? 'after'
                          : 'build';
            if (far === 'stopped') return { stop, tone: 'bad' };
            return { stop, tone: waitsForPerson(run, stop) ? 'you' : 'plain' };
        }
    }
}

/** Whether nothing happens until a person does something: approve, start their Claude Code, or merge. */
function waitsForPerson(run: Going['run'], stop: Stop): boolean {
    if (!run) return false;
    if (stop === 'after') return run.status === 'delivered';
    return run.left_alone || run.status === 'awaiting_approval' || run.status === 'awaiting_plan';
}

/** The project an agent looks at now, by the folder its latest step is in. */
function looksAt(wish: Pick<Wish, 'agents'>, projects: Touched[]): number | 'starts' {
    const steps = wish.agents.flatMap(({ steps }) => steps).reverse();
    for (const { does, what } of steps) {
        const path = does === 'searches' ? (lookedFor(what) ?? '') : what;
        const at = projects.findIndex(({ folder }) => path === folder || path.startsWith(`${folder}/`));
        if (at >= 0) return at;
    }
    return 'starts';
}

/** What the road of `wish` shows now. `without` are the planned tasks its person took out. */
export function sceneOf(
    wish: Pick<Wish, 'state' | 'agents'>,
    projects: Touched[],
    plan: Plan | null,
    tasks: Going[],
    without: number[] = [],
    added: number[] = [],
): Scene {
    const started = tasks.length > 0;
    const planned = plan
        ? [
              ...plan.tasks.filter((_, index) => !without.includes(index + 1)),
              ...plan.later.filter((_, index) => added.includes(index + 1)),
          ]
        : null;
    const lanes = projects.map(({ id, name, folder }) => ({
        project: id,
        name,
        used: started
            ? tasks.some((task) => task.project === id && task.far !== 'left_out')
            : wish.state === 'reading' || planned === null || planned.some((task) => task.project === folder),
    }));
    return {
        lanes,
        trucks: tasks.flatMap((task) => {
            const place = placeOf(task);
            const lane = projects.findIndex(({ id }) => id === task.project);
            return place && lane >= 0 ? [{ number: task.number, lane, ...place }] : [];
        }),
        wish: started ? null : wish.state === 'plan' ? 'yes' : 'wish',
        gate: started ? 'open' : wish.state === 'plan' ? 'you' : 'shut',
        robot: wish.state === 'reading' ? looksAt(wish, projects) : null,
    };
}

/** Numbers as a sentence says them: “1”, “1 and 2”, or “1, 2 and 3”. */
export const listed = (numbers: (number | string)[]) =>
    numbers.length > 1 ? `${numbers.slice(0, -1).join(', ')} and ${numbers.at(-1)}` : numbers.join('');

const tasksCalled = (numbers: number[]) => `${numbers.length > 1 ? 'tasks' : 'task'} ${listed(numbers)}`;
const first = (words: string) => words.charAt(0).toUpperCase() + words.slice(1);

/** What a task waits for among `tasks`, by number: those that aren't merged, as far as they are still wanted. */
export function open(waitsFor: number[], tasks: Pick<Going, 'number' | 'far'>[]): number[] {
    return waitsFor.filter((number) => {
        const before = tasks.find((task) => task.number === number);
        return before && before.far !== 'merged' && before.far !== 'left_out';
    });
}

/** Where a started task is, in a few words. */
export function saysOf(task: Going, tasks: Going[]): string {
    const { far, run } = task;
    switch (far) {
        case 'left_out':
            return 'You went on without it';
        case 'problem':
            return 'It didn’t start';
        case 'merged':
            return 'Merged';
        case 'waits': {
            const before = open(task.waits_for, tasks);
            return before.length > 0 ? `Starts once ${tasksCalled(before)} ${is(before)} merged` : 'Starts in a moment';
        }
        case 'stopped':
        case 'open':
            if (!run) return 'Starts in a moment';
            if (far === 'open' && placeOf(task)?.stop === 'after') return 'Approved, and not merged yet';
            return whereItIs(run, run.steps, run.left_alone);
    }
}

const is = (numbers: number[]) => (numbers.length > 1 ? 'are' : 'is');

/** What happens on the road now, in one or two sentences, with what a person has to do first. */
export function happens(tasks: Going[]): string {
    const kept = tasks.filter(({ far }) => far !== 'left_out');
    const merged = kept.filter(({ far }) => far === 'merged');
    if (kept.length === 0) return 'You went on without all of its tasks.';
    if (merged.length === kept.length) {
        return kept.length === 1 ? 'The task is merged. The wish is done.' : 'All tasks are merged. The wish is done.';
    }
    const numbers = (is: (task: Going) => boolean) => kept.filter(is).map(({ number }) => number);
    const stopped = numbers(({ far }) => far === 'stopped' || far === 'problem');
    const yours = numbers((task) => placeOf(task)?.tone === 'you');
    const working = numbers((task) => task.far === 'open' && placeOf(task)?.tone === 'plain');
    const said = [
        yours.length > 0 && `${first(tasksCalled(yours))} ${yours.length > 1 ? 'wait' : 'waits'} for you.`,
        stopped.length > 0 && `${first(tasksCalled(stopped))} stopped. Decide how to go on below.`,
        working.length > 0 && `${first(tasksCalled(working))} ${is(working)} on the way.`,
    ].filter((one) => one !== false);
    return said.length > 0 ? said.join(' ') : 'The next task starts in a moment.';
}
