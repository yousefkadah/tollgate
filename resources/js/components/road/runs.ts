import type { Provider, RunStatus } from '../../types';
import { type PlacedRun, type StoppedRun, type SystemMapData, type WaitingRef, doing } from '../map/system';

/** The places a run goes through on the road, from its project to its code host. */
export const everyStation = ['project', 'sandbox', 'rules', 'checks', 'gate', 'bridge', 'host', 'back'] as const;

export type Station = (typeof everyStation)[number];

/** One of the changes that went out last, as the dashboard has them. */
export interface DeliveredRun {
    id: number;
    title: string;
    project_id: number;
    agent: string;
    attempt: number;
    status: RunStatus;
    /** When something last happened to it: its delivery, or what became of its pull request. */
    at: string;
    provider: Provider | null;
    url: string | null;
    number: number | null;
    outcome: 'merged' | 'closed' | 'updated' | null;
}

/** A run on the road: where it is, what it does there, and what is known about it. */
export interface RoadRun {
    id: number;
    title: string;
    project: number;
    agent: string;
    attempt: number;
    status: RunStatus;
    station: Station;
    /** What it is doing, in a few words. */
    says: string;
    since: string;
    /** Whether it waits for the person who is looking. */
    yours: boolean;
    files: number | null;
    /** How many seconds this step usually takes in its project. */
    usually: number | null;
    /** About how many seconds its checks still take, while they run and if anyone can know. */
    left: number | null;
    stopped: Pick<StoppedRun, 'why' | 'ticket' | 'again'> | null;
    delivered: Pick<DeliveredRun, 'provider' | 'url' | 'number' | 'outcome'> | null;
}

const stations: Record<PlacedRun['at'], Station | null> = {
    sealed: 'project',
    agent: 'sandbox',
    scope: 'rules',
    verified: 'checks',
    reviewers: 'checks',
    finished: 'checks',
    approved: 'gate',
    delivered: 'bridge',
    merged: 'host',
    // Merged a while ago: only the look back is still to come.
    audit: null,
};

const ended: Partial<Record<RunStatus, string>> = {
    rejected: 'Broke a rule',
    failed: 'Failed',
    blocked: 'Not delivered',
    declined: 'Declined',
    stopped: 'Stopped by a person',
};

const fates = { merged: 'Merged', closed: 'Closed without merging', updated: 'Updated by a later attempt' };

/** Whether it is about a run. The number of anything else is not a run's. */
export const ofRun = ({ kind }: WaitingRef) => kind === 'change' || kind === 'plan' || kind === 'own_computer';

/** Every run on the road, each once, in the order the server gave them. */
export function runsOf(map: SystemMapData, delivered: DeliveredRun[], waiting: WaitingRef[]): RoadRun[] {
    const found = new Map<number, RoadRun>();
    const add = (run: RoadRun) => {
        if (!found.has(run.id)) found.set(run.id, run);
    };
    const out = new Map(delivered.map((run) => [run.id, run]));
    for (const run of map.runs) {
        const station = stations[run.at];
        if (!station) continue;
        const yours = waiting.some((item) => item.id === run.id && ofRun(item));
        add({
            id: run.id,
            title: run.title,
            project: run.project_id,
            agent: run.agent,
            attempt: run.attempt,
            status: run.status,
            station,
            says: doing(run, yours),
            since: run.since,
            yours,
            files: run.files,
            usually: run.usually,
            left: run.checks?.left_seconds ?? null,
            stopped: null,
            delivered: out.get(run.id) ?? null,
        });
    }
    for (const run of map.stopped) {
        add({
            ...blank(run, 'back'),
            says: ended[run.status] ?? 'Stopped',
            since: run.at,
            stopped: { why: run.why, ticket: run.ticket, again: run.again },
        });
    }
    for (const run of delivered) {
        add({
            ...blank(run, 'host'),
            says: run.outcome ? fates[run.outcome] : run.url ? 'Open for review' : 'Delivered',
            since: run.at,
            delivered: run,
        });
    }
    return [...found.values()];
}

function blank(
    run: Pick<DeliveredRun, 'id' | 'title' | 'project_id' | 'agent' | 'attempt' | 'status'>,
    station: Station,
): Omit<RoadRun, 'says' | 'since'> {
    const { id, title, project_id: project, agent, attempt, status } = run;
    const nothing = { yours: false, files: null, usually: null, left: null, stopped: null, delivered: null };
    return { id, title, project, agent, attempt, status, station, ...nothing };
}

/** Where a new run with the same task is written, or `null` if it can't be tried again. */
export function tryAgain(run: RoadRun): string | null {
    if (!run.stopped?.again) return null;
    const asked = new URLSearchParams({ project_id: String(run.project), again: String(run.id) });
    if (run.stopped.ticket) {
        asked.set('provider', run.stopped.ticket.provider);
        asked.set('reference', run.stopped.ticket.reference);
    }
    return `/runs/create?${asked}`;
}

/** A length of time in the fewest words, such as `4 min` or `2 h 10 min`. */
export function lasting(seconds: number): string {
    const minutes = Math.round(seconds / 60);
    if (minutes < 1) return 'less than a minute';
    if (minutes < 60) return `${minutes} min`;
    const hours = Math.floor(minutes / 60);
    if (hours >= 24) return hours < 48 ? '1 day' : `${Math.floor(hours / 24)} days`;
    return minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
}

export interface Pace {
    says: string;
    /** Whether it takes much longer than it usually does. */
    slow: boolean;
}

/** How long a run has been where it is, next to how long that usually takes, or how long is left. */
export function pace(run: Pick<RoadRun, 'since' | 'usually' | 'left'>, now: number): Pace {
    if (run.left !== null)
        return { says: run.left < 30 ? 'any moment now' : `about ${lasting(run.left)} left`, slow: false };
    const taken = Math.max(0, (now - new Date(run.since).getTime()) / 1000);
    if (run.usually === null) return { says: lasting(taken), slow: false };
    const slow = taken > Math.max(run.usually * 2, run.usually + 120);
    return { says: `${lasting(taken)}, usually ${lasting(run.usually)}`, slow };
}
