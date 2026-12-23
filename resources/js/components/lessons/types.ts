import type { RunStatus } from '../../types';

export type LessonState = 'proposed' | 'kept' | 'dismissed' | 'retired';

/** Something a run learned about its project, or a person wrote down for every run after it. */
export interface Lesson {
    id: number;
    project_id: number;
    project: string;
    text: string;
    path: string | null;
    state: LessonState;
    /** Whether a person changed an agent's words. */
    edited: boolean;
    from: { run: number; title: string } | null;
    written_by: string | null;
    decided_by: string | null;
    decided_at: string | null;
    created_at: string;
    /** Whether the change it came from was closed or reverted since. */
    undone: boolean;
    doubts: { run: number; why: string; at: string }[];
    /** The latest runs that were told it, newest first. */
    told: { run: number; status: RunStatus }[];
    may_decide: boolean;
}

export interface FirstTime {
    passed: number;
    of: number;
}

/** How lessons stand in one project. */
export interface Standing {
    id: number;
    name: string;
    /** Whether its rules let agents leave lessons; null if they can't be read. */
    on: boolean | null;
    may_write: boolean;
    /** What the next agent reads below its task, word for word. */
    brief: string;
    with: FirstTime;
    without: FirstTime;
}

/** A run whose lessons wait for its change to be decided about. */
export interface OnTheWay {
    run: number;
    title: string;
    project_id: number;
    lessons: number;
}

export interface ToldLesson {
    id: number;
    text: string;
    path: string | null;
}

/** What a run's page says about lessons. */
export interface RunLessons {
    told: ToldLesson[];
    left: Lesson[];
    /** Why those it left don't count yet, or never will. */
    refusal: string | null;
}
