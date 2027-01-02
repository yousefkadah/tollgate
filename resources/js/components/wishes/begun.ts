import type { TicketSource } from '../../types';
import type { Place } from './types';

/** A ticket whose words are in the form, and what it said. */
export interface Taken extends TicketSource {
    project_id: number;
    words: string;
}

/** What the form says, and the ticket it comes from. */
export interface Said {
    words: string;
    taken: Taken | null;
}

/** A wish someone began to write. */
export interface Begun extends Said {
    organization: number;
    /** The projects they ticked, if they did. */
    picked: number[] | null;
    place: Place | null;
    /** The names of the files they attached. A page can't keep the files. */
    files: string[];
}

const UNDER = 'tollgate:new-wish';

/** The wish this tab still knows, which somebody began and didn't send. */
export function begun(): Begun | null {
    try {
        const kept = JSON.parse(sessionStorage.getItem(UNDER) ?? 'null') as Begun | null;
        return kept && typeof kept.words === 'string' ? kept : null;
    } catch {
        return null;
    }
}

export function keep(wish: Begun) {
    const isEmpty = wish.words.trim() === '' && wish.picked === null && wish.files.length === 0;
    try {
        if (isEmpty) sessionStorage.removeItem(UNDER);
        else sessionStorage.setItem(UNDER, JSON.stringify(wish));
    } catch {
        // It holds for as long as the page is open.
    }
}

const same = (one: TicketSource | null, other: TicketSource | null) =>
    one !== null && other !== null && one.provider === other.provider && one.reference === other.reference;

/** Whether what a loaded ticket says isn't in the form, because the person wrote something themselves. */
export const isBeside = ({ taken }: Said, loaded: Taken | null) => loaded !== null && !same(taken, loaded);

/**
 * What the form says once `loaded` is there. Its words take the place of nothing, or of another ticket's that nobody
 * changed. They never take the place of what someone wrote.
 */
export function takeIn(said: Said, loaded: Taken | null): Said {
    if (!isBeside(said, loaded)) return said;
    const isTheirs = said.words.trim() !== '' && said.words !== said.taken?.words;
    return isTheirs ? said : { words: loaded!.words, taken: loaded };
}

/** What the form says without its ticket. */
export const takeOut = ({ words, taken }: Said): Said => ({ words: words === taken?.words ? '' : words, taken: null });
