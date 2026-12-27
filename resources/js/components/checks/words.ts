import { lasting } from '../road/runs';

/** One required check while the checks of a run go on. */
export interface CheckSoFar {
    name: string;
    state: 'waiting' | 'running' | 'passed' | 'failed';
    /** How long it took, or runs so far. */
    seconds: number | null;
    /** How long it usually takes to pass here, if it ever did. */
    usually_seconds: number | null;
    /** Whether it runs much longer than it usually does. */
    late: boolean;
}

/** How far the checks of a run are, while they run. */
export interface Checking {
    checks: CheckSoFar[];
    done: number;
    /** About how long all of them still take, if anyone can know. */
    left_seconds: number | null;
    /** How long nothing was heard from them, once that is too long. */
    silent_seconds: number | null;
    /** How long the computer slept meanwhile. */
    asleep_seconds: number;
    /** Set when a worker has them. It doesn't say which one runs. */
    worker: { name: string | null; seconds: number | null } | null;
}

/** What goes on, as a title. */
export function headline({ checks, done, worker, silent_seconds }: Checking): string {
    if (silent_seconds !== null) return 'The checks stand still';
    if (worker) return worker.name ? `${worker.name} runs the checks` : 'The checks wait for a worker';
    if (checks.some((check) => check.state === 'running')) {
        return checks.length === 1 ? 'Your check runs' : `Check ${done + 1} of ${checks.length} runs`;
    }
    return done === 0 ? 'The checks are getting ready' : 'The checks are nearly done';
}

/** How long is left, or why nobody can say. */
export function left({ checks, left_seconds, silent_seconds, worker }: Checking): string {
    if (silent_seconds !== null) return `Nothing heard for ${lasting(silent_seconds)}`;
    if (left_seconds !== null) return left_seconds < 30 ? 'Any moment now' : `About ${lasting(left_seconds)} left`;
    if (worker && worker.name === null) return 'Not started yet';
    return isFresh({ checks }) ? 'No estimate yet' : 'Longer than usual';
}

/** Below this many percent, a battery may well be empty before the work is done. */
const LOW = 30;

export const isLow = (percent: number) => percent < LOW;

/** What someone does about a Mac that works on its battery. `what` stops when that is empty. */
export function onBattery(percent: number, what: string): string {
    return isLow(percent)
        ? `Plug this Mac in. Its battery is at ${percent}%, and ${what} if it runs out.`
        : `This Mac runs on its battery, at ${percent}%. This is hard work for it, so plug it in if you can.`;
}

/** Whether one still to be done never passed here, so that nobody knows how long it takes. */
export function isFresh({ checks }: Pick<Checking, 'checks'>): boolean {
    return checks.some((check) => check.usually_seconds === null && !isDone(check));
}

/** The time beside one check. */
export function time({ state, seconds, usually_seconds: usually }: CheckSoFar): string {
    const took = seconds === null ? null : brief(seconds);
    if (state === 'passed') return took ? `Passed in ${took}` : 'Passed';
    if (state === 'failed') return took ? `Failed after ${took}` : 'Failed';
    if (state === 'running') {
        if (took === null) return 'Running';
        return usually === null ? `${took} so far` : `${took}, usually ${brief(usually)}`;
    }
    return usually === null ? 'Not yet' : `Usually ${brief(usually)}`;
}

const isDone = ({ state }: CheckSoFar) => state === 'passed' || state === 'failed';

/** A length of time, to the second while it is short. */
export function brief(seconds: number): string {
    return seconds < 90 ? `${seconds} s` : lasting(seconds);
}

/** How much of the whole each check is, and how much of it is behind it, both from 0 to 1. */
export function shares({ checks, worker }: Checking): { of: number; done: number }[] {
    // Without a time for each, they count the same.
    const known = checks.every((check) => check.usually_seconds !== null);
    const long = checks.map((check) => (known ? Math.max(check.usually_seconds ?? 1, 1) : 1));
    const whole = long.reduce((sum, one) => sum + one, 0);
    // A worker goes through them in order, so its time says about how far it is.
    let spent = known ? (worker?.seconds ?? 0) : 0;
    return checks.map((check, index) => {
        const of = long[index] / whole;
        if (isDone(check)) return { of, done: 1 };
        if (check.state === 'running') {
            const usually = check.usually_seconds;
            // It is never full before it is done.
            return { of, done: usually === null ? 0.5 : Math.min((check.seconds ?? 0) / Math.max(usually, 1), 0.95) };
        }
        const done = Math.min(spent / long[index], index === checks.length - 1 ? 0.95 : 1);
        spent = Math.max(0, spent - long[index]);
        return { of, done };
    });
}
