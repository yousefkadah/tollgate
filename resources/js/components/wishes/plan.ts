import type { Corrections, Plan } from './types';

export const asItIs: Corrections = { answers: [], without: [], added: [], note: null };

/** A part of a plan as it will be started: one of its tasks, or a piece for later that someone wants now. */
export interface Part {
    /** Its number once the plan starts. */
    number: number;
    /** The tasks it starts after, by the same numbers. */
    after: number[];
}

/**
 * What the tasks of `plan` will be called once `corrections` hold, by their place in the plan.
 * Those that are out have none. The trust core decides the same when the tasks start.
 */
export function partsOf(plan: Plan, { without }: Pick<Corrections, 'without'>): (Part | null)[] {
    const numbers = new Map<number, number>();
    plan.tasks.forEach((_, index) => {
        if (!without.includes(index + 1)) numbers.set(index + 1, numbers.size + 1);
    });
    return plan.tasks.map((task, index) => {
        const number = numbers.get(index + 1);
        if (number === undefined) return null;
        const after = new Set<number>();
        // Whoever waited for a task that is out waits for what that one waited for.
        const open = [...task.waits_for];
        for (let before = open.pop(); before !== undefined; before = open.pop()) {
            const kept = numbers.get(before);
            if (kept === undefined) open.push(...(plan.tasks[before - 1]?.waits_for ?? []));
            else after.add(kept);
        }
        return { number, after: [...after].sort((a, b) => a - b) };
    });
}

/** How many tasks start with a yes now. */
export const starting = (plan: Plan, { without, added }: Corrections) =>
    plan.tasks.length - without.length + added.length;

/** The folders of the projects a yes changes now. */
export const changed = (plan: Plan, { without, added }: Corrections) => [
    ...new Set([
        ...plan.tasks.filter((_, index) => !without.includes(index + 1)).map(({ project }) => project),
        ...plan.later.filter((_, index) => added.includes(index + 1)).map(({ project }) => project),
    ]),
];

/** Whether there is anything in `corrections` that the agent should know before it plans again. */
export const corrected = ({ answers, without, added, note }: Corrections) =>
    answers.some((answer) => answer.trim() !== '') || without.length + added.length > 0 || Boolean(note?.trim());

/** `numbers` with `number` in it, or without it where it was. */
export const toggled = (numbers: number[], number: number) =>
    numbers.includes(number) ? numbers.filter((one) => one !== number) : [...numbers, number].sort((a, b) => a - b);
