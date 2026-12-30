import type { FirstTime } from '../lessons/types';

export type Kind = 'instructions' | 'skill' | 'setup';

/** How an agent may be started: `page` and `terminal` are Claude Code on someone's own computer. */
export type WayKey = 'page' | 'terminal' | 'claude-code' | 'codex' | 'gemini' | 'acp' | 'command';

export type Reader = 'claude' | 'codex' | 'gemini';

/** Who gets files at its start: an agent that looks for them, or the one Tollgate hands them to. */
export type Reads = Reader | 'handed';

export interface Way {
    key: WayKey;
    /** Whose files it gets at its start. */
    reads: Reads | 'unknown';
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
    /** Whether it is too long. The agent that is handed its files doesn't get this one. */
    over: boolean;
}

/** What is committed for agents on the project's branch. */
export interface Files {
    problem: string | null;
    list: { path: string; kind: Kind; may_change: boolean | null }[];
    more: number;
    given: Partial<Record<Reads, Start[]>>;
    limits: Partial<Record<Reads, number>>;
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
