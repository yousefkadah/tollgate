import { useSyncExternalStore } from 'react';

/** What a person marked in a report: the points for the next run, and what they add to them. */
export interface Marks {
    ticked: number[];
    /** Their note on each point, by its number. */
    notes: Record<number, string>;
    /** What goes for all of them. */
    more: string;
}

export const none: Marks = { ticked: [], notes: {}, more: '' };

/*
 * The marks are made on the report's page and used on the form of the next run, and they are nobody
 * else's to read. So they stay in this tab, and out of the address.
 */
const kept = new Map<number, Marks>();
const listeners = new Set<() => void>();
const nameOf = (run: number) => `tollgate-report-${run}`;

function marksOf(run: number): Marks {
    const known = kept.get(run);
    if (known) return known;
    let marks = none;
    try {
        marks = { ...none, ...(JSON.parse(window.sessionStorage.getItem(nameOf(run)) ?? '{}') as Partial<Marks>) };
    } catch {
        // Marks that don't read are made again.
    }
    kept.set(run, marks);
    return marks;
}

function changed(run: number, marks: Marks) {
    kept.set(run, marks);
    listeners.forEach((listener) => listener());
}

export function mark(run: number, changes: Partial<Marks>) {
    const marks = { ...marksOf(run), ...changes };
    window.sessionStorage.setItem(nameOf(run), JSON.stringify(marks));
    changed(run, marks);
}

/** Forgets the marks once their run was started. */
export function forget(run: number) {
    window.sessionStorage.removeItem(nameOf(run));
    changed(run, none);
}

function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => listeners.delete(listener);
}

export const useMarks = (run: number): Marks =>
    useSyncExternalStore(
        subscribe,
        () => marksOf(run),
        () => none,
    );
