import type { Spot } from './places';
import { type RoadRun, type Station, everyStation } from './runs';

/** What the road looked like when this person last saw it, kept in their browser. */
export interface Seen {
    at: number;
    runs: Record<string, { station: Station; outcome: string | null }>;
}

/** What is new about a run since then. */
export interface News {
    run: RoadRun;
    says: string;
}

export function seenNow(runs: RoadRun[], at: number): Seen {
    const outcome = (run: RoadRun) => run.delivered?.outcome ?? null;
    return {
        at,
        runs: Object.fromEntries(runs.map((run) => [run.id, { station: run.station, outcome: outcome(run) }])),
    };
}

/**
 * Reads what the browser kept. Anything else than that counts as nothing, and so does a run at a
 * station this road doesn't have: another version of Tollgate may have kept it.
 */
export function readSeen(kept: string | null): Seen | null {
    if (!kept) return null;
    try {
        const seen = JSON.parse(kept) as Partial<Seen> | null;
        if (typeof seen?.at !== 'number' || typeof seen.runs !== 'object' || seen.runs === null) return null;
        const known = Object.entries(seen.runs).filter(([, run]) => everyStation.includes(run?.station));
        return { at: seen.at, runs: Object.fromEntries(known) };
    } catch {
        return null;
    }
}

/** What happened since: the runs a person would want to hear about, what waits for them first. */
export function newsSince(seen: Seen | null, runs: RoadRun[]): News[] {
    if (!seen) return [];
    const told = runs.flatMap((run): (News & { first: number })[] => {
        const before = seen.runs[run.id];
        const after = new Date(run.since).getTime() > seen.at;
        // One that wasn't on the road may only have been pushed off it by others.
        if (before ? before.station === run.station && before.outcome === (run.delivered?.outcome ?? null) : !after) {
            return [];
        }
        switch (run.station) {
            case 'gate':
                return run.yours ? [{ run, says: 'waits for you', first: 0 }] : [];
            case 'back':
                return [{ run, says: 'was turned back', first: 1 }];
            case 'host':
                if (run.delivered?.outcome === 'merged') return [{ run, says: 'was merged', first: 2 }];
                if (run.delivered?.outcome === 'closed') return [{ run, says: 'was closed without merging', first: 1 }];
                return [{ run, says: 'was delivered', first: 3 }];
            default:
                return run.yours ? [{ run, says: 'waits for you', first: 0 }] : [];
        }
    });
    return told.sort((a, b) => a.first - b.first).map(({ run, says }) => ({ run, says }));
}

/** Where a run stood when this person last looked, for its truck to start from. */
export function stoodAt(seen: Seen | null, run: RoadRun, spots: (station: Station) => Spot[]): Spot | null {
    const before = seen?.runs[run.id];
    if (!before || before.station === run.station) return null;
    return spots(before.station)[0] ?? null;
}
