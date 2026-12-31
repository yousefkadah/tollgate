import type { RunStatus } from '../../types';

/** A point of a report. Its number is its place in the report, whatever the report calls it. */
export interface Point {
    number: number;
    title: string;
}

/** A stretch of a report: a point, or the words between points. */
export interface Passage {
    text: string;
    point: Point | null;
}

/** A run that was started from a report, about some of its points or, without any, about all of it. */
export interface Fix {
    id: number;
    status: RunStatus;
    points: number[];
}

/** What a run that only analyzed found, on that run's page. */
export interface Analysis {
    passages: Passage[];
    fixes: Fix[];
    /** Those that wait until their person starts their own Claude Code. */
    left_alone: number[];
    may_start: boolean;
}

/** What a person picked from a report for another run. */
export interface Picked {
    run: number;
    /** The commit the report is about. */
    commit: string | null;
    points: (Point & { text: string })[];
    /** The whole report, where no points were picked. */
    text: string | null;
    /** What a reader of the report wouldn't see. It isn't in the texts. */
    hidden: string[];
}
