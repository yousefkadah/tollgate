import type { RunStatus, Severity } from '../../types';

export interface Part {
    name: string;
    does: string;
    path: string | null;
    /** The other parts it uses, by name. */
    uses: string[];
}

export interface Mapped {
    id: number;
    commit: string | null;
    about: string;
    parts: Part[];
}

export interface Suggestion {
    id: number;
    project_id: number;
    title: string;
    why: string;
    change: string;
    /** How much work it is. Empty for a security point. */
    size: 'small' | 'medium' | 'large' | '';
    /** The security point it is about, and how bad it is, when a check-up found it. */
    point?: string | null;
    weight?: Severity | null;
    places: { path: string; line: number | null }[];
    state: 'open' | 'started' | 'turned_down';
    reason: string | null;
    decided_by: string | null;
    startable: boolean;
    /** The places the rules in force keep from agents. With any, a person has to make the change. */
    kept_from_agents: string[];
    run: { id: number; status: RunStatus; merged: boolean } | null;
}

/** Whether `suggestion` shows in `part`: one of its places is in the part's file or folder. */
export function shows(suggestion: Suggestion, part: Part): boolean {
    const { path } = part;
    if (!path) return false;
    return suggestion.places.some((place) => place.path === path || place.path.startsWith(`${path}/`));
}
