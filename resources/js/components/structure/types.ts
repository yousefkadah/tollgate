import type { RunStatus } from '../../types';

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
    size: 'small' | 'medium' | 'large';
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
