import type { RunStatus } from '../../types';

/** A system an organization built itself, and its lists of tasks that Tollgate can read. */
export interface System {
    /** The name of its server. */
    name: string;
    lists: string[];
}

/** An open task as that system lists it. */
export interface OpenTask {
    /** Such as `desk-tickets#12`. */
    reference: string;
    title: string;
    status: string | null;
    priority: string | null;
    assignee: string | null;
    /** Whether anybody has it, which some systems say without a name, and some not at all. */
    taken: boolean | null;
    project: string | null;
    due: string | null;
    /** The last run that started from it. */
    run: { id: number; status: RunStatus } | null;
}

export interface Open {
    tasks: OpenTask[];
    /** Whether the system has more than it gives at once. */
    more: boolean;
}

/** `desk-tickets` as people write it. */
export const listName = (list: string) => {
    const words = list.replaceAll('-', ' ');
    return words.charAt(0).toUpperCase() + words.slice(1);
};

/** What the system knows a task by, without its list. */
export const numberOf = (reference: string) => reference.slice(reference.indexOf('#') + 1);

/** The list a reference is on, if the system has it. */
export const listOf = (reference: string | null | undefined, lists: string[]) =>
    lists.find((list) => reference?.startsWith(`${list}#`));

/** The tasks in which every word of `query` is found: in the title, or in whose it is, its status and so on. */
export function matching(tasks: OpenTask[], query: string): OpenTask[] {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    return tasks.filter(({ reference, title, status, priority, assignee, project }) => {
        const said = [`#${numberOf(reference)}`, title, status, priority, assignee, project]
            .filter(Boolean)
            .join(' ')
            .toLowerCase();
        return words.every((word) => said.includes(word));
    });
}

/** The task someone typed the number of, if it isn't among `tasks`: one that is done, or further back. */
export function typed(query: string, list: string, tasks: OpenTask[]): string | null {
    const id = query.trim().replace(`${list}#`, '').replace(/^#/, '');
    if (!/^[A-Za-z0-9_.:-]{1,100}$/.test(id) || !/\d/.test(id)) return null;
    const reference = `${list}#${id}`;
    return tasks.some((task) => task.reference === reference) ? null : reference;
}

/** Whether `due`, such as `2026-12-31`, is over on `today`. */
export const isOver = (due: string | null, today: Date) => {
    const day = [today.getFullYear(), today.getMonth() + 1, today.getDate()]
        .map((part) => String(part).padStart(2, '0'))
        .join('-');
    return due !== null && /^\d{4}-\d{2}-\d{2}$/.test(due) && due < day;
};
