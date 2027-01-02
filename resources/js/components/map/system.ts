import type { Provider, RunStatus } from '../../types';
import { OWN_COMPUTER } from '../rules/summary';

/** One run on the dashboard's map. */
export interface PlacedRun {
    id: number;
    title: string;
    project: string | null;
    project_id: number;
    agent: string;
    attempt: number;
    status: RunStatus;
    /** The step it is on, or `reviewers` while they read its change, or `audit` until its look back. */
    at:
        | 'sealed'
        | 'agent'
        | 'scope'
        | 'verified'
        | 'reviewers'
        | 'approved'
        | 'delivered'
        | 'merged'
        | 'finished'
        | 'audit';
    since: string;
    /** Whether it waits for its person, because nobody has Claude Code at work on it. */
    unopened: boolean;
    /** How many files it changed, once its agent is done. */
    files: number | null;
    /** How many seconds this step usually takes there, once enough runs have shown it. */
    usually: number | null;
    /** How far its checks are, while they run. A worker doesn't say which one runs. */
    checks: { done: number; of: number; now: string | null; left_seconds: number | null } | null;
}

/** A run that ended before anything was delivered. */
export interface StoppedRun {
    id: number;
    title: string;
    project_id: number;
    agent: string;
    attempt: number;
    status: RunStatus;
    why: string | null;
    at: string;
    /** The ticket its task came from. */
    ticket: { provider: Provider; reference: string } | null;
    /** Whether its task can be tried again. */
    again: boolean;
}

/** Everything the dashboard's map draws, as the server read it. */
export interface SystemMapData {
    sources: Provider[];
    hosts: string[];
    /** The agents that worked last, latest first. */
    agents: string[];
    /** How many proposals nobody has started or dismissed. */
    proposals: number;
    /** What Tollgate starts by itself in some project. */
    autopilot: { starts: boolean; retries: boolean };
    runs: PlacedRun[];
    /** The runs that were turned back this week and not tried again, latest first. */
    stopped: StoppedRun[];
}

/** What waits for the person reading the page, by what it is. */
export interface WaitingRef {
    kind:
        | 'change'
        | 'plan'
        | 'wish'
        | 'own_computer'
        | 'rules'
        | 'proposal'
        | 'ticket'
        | 'lessons'
        | 'arrival'
        | 'person'
        | 'link'
        | 'code'
        | 'sign_in'
        | 'route'
        | 'backup';
    id: number;
}

/** The most runs of a kind the server places. */
export const MOST = 50;

/** What a run on the map is doing, in a few words. */
export function doing(run: PlacedRun, yours: boolean): string {
    switch (run.at) {
        case 'sealed':
            return run.status === 'queued' ? 'Waiting to start' : 'Sealing a copy';
        case 'agent':
            if (run.status === 'awaiting_plan') return yours ? 'Its plan waits for you' : 'Its plan waits for a person';
            if (run.agent !== OWN_COMPUTER) return 'Working';
            if (run.unopened) return yours ? 'Waits for you and your Claude Code' : 'Waits for its person';
            return 'At work on its person’s computer';
        case 'scope':
            return 'At the gate';
        case 'verified':
            if (!run.checks?.now || run.checks.of === 1) return 'Checks are running';
            return `Check ${run.checks.done + 1} of ${run.checks.of} runs`;
        case 'reviewers':
            return 'Reviewers are reading';
        case 'approved':
            return yours ? 'Waits for you' : 'Waits for an approval';
        case 'delivered':
            return 'On its way out';
        case 'merged':
            return 'Open for review';
        case 'finished':
            return 'Finishing';
        case 'audit':
            return 'Merged';
    }
}
