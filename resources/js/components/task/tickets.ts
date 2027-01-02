import type { Project, Provider, RunStatus } from '../../types';
import type { OnePress } from '../integrations/services';

/** A service tickets can come from. */
export interface Tracker {
    provider: Provider;
    name: string;
    connected: boolean;
    /** What an organization's own system keeps its tasks in. */
    lists: string[];
    /** How one press connects it, if that is enough. */
    one_press: OnePress | null;
}

/** Where an organization's tickets can come from. */
export interface Trackers {
    all: Tracker[];
    /** Whether this person may connect one that isn't. */
    may_connect: boolean;
}

/** An open ticket as its tracker lists it. */
export interface OpenTicket {
    /** Such as `acme/shop#12`, `ENG-12` or `desk-tickets#12`. */
    reference: string;
    title: string;
    status: string | null;
    priority: string | null;
    assignee: string | null;
    /** Whether anybody has it, which some trackers say without a name, and some not at all. */
    taken: boolean | null;
    project: string | null;
    due: string | null;
    /** The last run that started from it. */
    run: { id: number; status: RunStatus } | null;
}

export interface Open {
    tickets: OpenTicket[];
    /** Whether the tracker has more than it gives at once. */
    more: boolean;
    /** The only projects or teams there this person is shown the tickets of, if it isn't all. */
    only: string[] | null;
}

/** A list of tickets: of a repository, in an organization's own system, or all a tracker has. */
export interface List {
    /** What tells it from the others. */
    key: string;
    name: string;
    /** The project it is asked for. */
    project: number;
    /** Whether that project's code is where its tickets are. */
    ofProject: boolean;
    /** What the own system calls it. */
    list?: string;
    /** What stands before the number of each ticket on it. */
    before: string;
}

const examples: Partial<Record<Provider, string>> = {
    github: 'owner/repo#12',
    gitlab: 'group/project#12',
    jira: 'ENG-12',
    linear: 'ENG-12',
};

/** How a ticket is named there. */
export const exampleOf = ({ provider, lists }: Tracker) => examples[provider] ?? `${lists[0]}#12`;

/** The lists `tracker` has for work on `projects`. None on a code host that none of them is on. */
export function listsOf({ provider, name, lists }: Tracker, projects: Project[]): List[] {
    const [first] = projects;
    if (first === undefined) return [];
    if (provider === 'own_system') {
        return lists.map((list) => ({
            key: list,
            name: listName(list),
            project: first.id,
            ofProject: false,
            list,
            before: `${list}#`,
        }));
    }
    if (provider === 'jira' || provider === 'linear') {
        return [{ key: provider, name, project: first.id, ofProject: false, before: '' }];
    }
    return projects
        .filter((project) => project.code_host === provider)
        .map(({ id, name, repo }) => ({
            key: String(id),
            name,
            project: id,
            ofProject: true,
            before: `${repo}#`,
        }));
}

/** `desk-tickets` as people write it. */
export const listName = (list: string) => {
    const words = list.replaceAll('-', ' ');
    return words.charAt(0).toUpperCase() + words.slice(1);
};

/** What people there know a ticket by, without the list it is on. */
export const numberOf = (reference: string) => reference.slice(reference.indexOf('#') + 1);

/** The list a ticket is on, if it is one of `lists`. */
export const listOf = (reference: string | null | undefined, lists: List[]) =>
    lists.find(({ before }) => reference?.startsWith(before));

/** The tickets in which every word of `query` is found: in the title, or in whose it is, its status and so on. */
export function matching(tickets: OpenTicket[], query: string): OpenTicket[] {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    return tickets.filter(({ reference, title, status, priority, assignee, project }) => {
        const said = [`#${numberOf(reference)}`, title, status, priority, assignee, project]
            .filter(Boolean)
            .join(' ')
            .toLowerCase();
        return words.every((word) => said.includes(word));
    });
}

/**
 * The ticket someone typed the number of, if it isn't among `tickets`: one that is done, further back, or in another
 * place. `before` is what stands before a number on the list they look at.
 */
export function typed(query: string, { provider }: Tracker, before: string, tickets: OpenTicket[]): string | null {
    const reference = named(query.trim(), provider, before);
    return reference === null || tickets.some((ticket) => ticket.reference === reference) ? null : reference;
}

function named(query: string, provider: Provider, before: string): string | null {
    if (provider === 'jira' || provider === 'linear') {
        return /^[a-z][a-z0-9_]*-\d+$/i.test(query) ? query.toUpperCase() : null;
    }
    const elsewhere = provider !== 'own_system' && /^[\w.-]+(\/[\w.-]+)+#\d+$/.test(query);
    if (elsewhere) return query;
    const id = (before !== '' && query.startsWith(before) ? query.slice(before.length) : query).replace(/^#/, '');
    const isOne = provider === 'own_system' ? /^[A-Za-z0-9_.:-]{1,100}$/.test(id) && /\d/.test(id) : /^\d+$/.test(id);
    return isOne && before !== '' ? before + id : null;
}

/** Whether `due`, such as `2026-12-31`, is over on `today`. */
export const isOver = (due: string | null, today: Date) => {
    const day = [today.getFullYear(), today.getMonth() + 1, today.getDate()]
        .map((part) => String(part).padStart(2, '0'))
        .join('-');
    return due !== null && /^\d{4}-\d{2}-\d{2}$/.test(due) && due < day;
};

/** `Jira, GitLab and Linear`. */
export const together = (names: string[]) =>
    names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
