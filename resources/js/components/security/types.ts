import type { Severity } from '../../types';
import type { IconName } from '../icons';

/** What was said of a point: it holds, it doesn't, it is about nothing here, or nobody said. */
export type PointState = 'met' | 'open' | 'not_relevant' | 'unanswered';

export interface Place {
    path: string;
    line: number | null;
}

/** One thing that keeps a feature safe, with what was said of it, if someone looked. */
export interface Point {
    key: string;
    title: string;
    detail: string;
    weight: Severity;
    state?: PointState | null;
    why?: string | null;
    fix?: string | null;
    places?: Place[] | null;
}

/** A security list: what keeps one kind of feature safe. */
export interface Topic {
    key: string;
    name: string;
    about: string;
    points: Point[];
}

/** Why a run is about a list. */
export interface Found {
    how: 'task' | 'person' | 'earlier' | 'change';
    word?: string | null;
    path?: string | null;
}

export interface RunTopic extends Topic {
    /** Whether the run's agents were told the list before they started. */
    told: boolean;
    found: Found[];
}

/** The lists that are about a run, and what a check of its change said. */
export interface RunSecurity {
    topics: RunTopic[];
    check: {
        by: string | null;
        at: string | null;
        summary: string | null;
        /** Why the check says nothing, if it came to nothing. */
        why_not: string | null;
        /** Whether it counts toward the approvals the change needs. */
        counts: boolean;
    } | null;
    /** Whether the rules have an agent check it. */
    wanted: boolean;
    /** The points whoever approves has to have looked at, by key. */
    look_at: string[];
    /** What the requester types to have their own Claude Code check it. */
    command: string | null;
}

/** What stands for the check itself among the points to look at, when it came to nothing. */
export const NOT_CHECKED = 'unchecked';

const icons: Record<string, IconName> = {
    login: 'key',
    admin: 'crown',
    customer_data: 'contact',
    marketing: 'megaphone',
    payments: 'card',
    uploads: 'upload',
    api: 'webhook',
    forms: 'form',
};

export const topicIcon = (key: string): IconName => icons[key] ?? 'guard';

const order: PointState[] = ['open', 'unanswered', 'met', 'not_relevant'];
const heavy: Severity[] = ['critical', 'high', 'medium', 'low'];

/** Whether someone has to look at a point. */
export const isOpen = (point: Point) => point.state === 'open' || point.state === 'unanswered';

/** The points as they are read: what is open first, and the heaviest of those before the others. */
export function sorted(points: Point[]): Point[] {
    const rank = (point: Point) => (point.state ? order.indexOf(point.state) : order.length);
    const weight = (point: Point) => (isOpen(point) ? heavy.indexOf(point.weight) : 0);
    return [...points].sort((a, b) => rank(a) - rank(b) || weight(a) - weight(b));
}

export const points = (count: number) => (count === 1 ? '1 point' : `${count} points`);

/** How a list stands, in a few words. */
export function standing(all: Point[]): string {
    const count = (state: PointState) => all.filter((point) => point.state === state).length;
    const parts = [
        [count('open'), 'open'],
        [count('unanswered'), 'not answered'],
        [count('met'), 'met'],
        [count('not_relevant'), 'not about this'],
    ] as const;
    return parts
        .filter(([number]) => number > 0)
        .map(([number, says]) => `${number} ${says}`)
        .join(', ');
}

/** Why a run is about a list, for whoever reads its page. */
export function because({ how, word, path }: Found): string {
    switch (how) {
        case 'task':
            return word ? `the task says “${word}”` : 'of what the task says';
        case 'person':
            return 'someone added it';
        case 'earlier':
            return 'the attempt before was about it';
        case 'change':
            if (path && word) return `the change adds “${word}” to ${path}`;
            return path ? `the change touches ${path}` : 'of what the change touches';
    }
}

/** The most a note to an agent may hold. */
const MOST_NOTES = 4000;

/** What to tell the agent when a change goes back because of what is open. */
export function fixes(open: Point[]): string {
    const lines = open.map(({ title, detail, fix, places }) => {
        const at = (places ?? []).map((place) => (place.line ? `${place.path}:${place.line}` : place.path));
        return `- ${title}: ${fix ?? detail}${at.length > 0 ? ` (${at.join(', ')})` : ''}`;
    });
    const notes = ['The security check left these points open. Fix them:', ...lines].join('\n');
    return notes.length <= MOST_NOTES ? notes : `${notes.slice(0, MOST_NOTES - 1)}…`;
}
