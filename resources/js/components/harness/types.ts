import type { FirstTime } from '../lessons/types';

export type Kind = 'instructions' | 'skill' | 'setup';

/** How an agent may be started: `page` and `terminal` are Claude Code on someone's own computer. */
export type WayKey = 'page' | 'terminal' | 'claude-code' | 'codex' | 'gemini' | 'acp' | 'command';

export type Reader = 'claude' | 'codex' | 'gemini';

export interface Way {
    key: WayKey;
    /** Whose files it is given at its start. */
    reads: Reader | 'nothing' | 'unknown';
}

/** What a project's rules and runs say, which is there at once. */
export interface Harness {
    project: { id: number; name: string };
    readable: boolean;
    ways: Way[];
    usual: WayKey | null;
    lessons: { on: boolean | null; kept: number };
    services: number;
    kept_in: {
        /** One list for each level of rules that says so. A file has to be in all of them. */
        writable: string[][];
        protected: string[];
        max_changed_files: number | null;
        budget_cents: number | null;
    };
    checked: { checks: string[]; reviewers: string[]; security: boolean };
    learned: { first: FirstTime; sent_back: number; delivered: number };
}

/** A file an agent is given when it starts. */
export interface Start {
    path: string;
    /** The file that names it, if it isn't read for its own name. */
    through: string | null;
    characters: number;
    over: boolean;
}

/** What is committed for agents on the project's branch. */
export interface Files {
    problem: string | null;
    list: { path: string; kind: Kind; may_change: boolean | null }[];
    more: number;
    given: Partial<Record<Reader, Start[]>>;
    limits: Partial<Record<Reader, number>>;
}

/** How long what a project tells its agents is. */
export interface Length {
    project_id: number;
    read: boolean;
    problem: string | null;
    longest: Start | null;
}

/** A file a change touches that tells later agents something. */
export interface Taught {
    path: string;
    kind: Kind;
}
