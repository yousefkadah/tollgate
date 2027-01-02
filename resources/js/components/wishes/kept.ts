import { useState } from 'react';

import { asItIs } from './plan';
import type { Corrections } from './types';

const under = (wish: number) => `tollgate:wish:${wish}`;

/** What was corrected in the plan of `wish` from `askedAt`, if this tab still knows. */
export function keptFor(wish: number, askedAt: string): Corrections | null {
    try {
        const kept = JSON.parse(sessionStorage.getItem(under(wish)) ?? 'null') as
            | ({ of: string } & Partial<Corrections>)
            | null;
        if (kept?.of !== askedAt) return null;
        const { answers, without, added, note } = { ...asItIs, ...kept };
        return { answers, without, added, note };
    } catch {
        return null;
    }
}

/**
 * The corrections to a plan, which stay in this tab while the person looks at other pages. A new
 * plan starts anew. `chosen` is what the tasks were started with, or what another plan was asked
 * with and never came.
 */
export function useCorrections(
    { id, asked_at, chosen }: { id: number; asked_at: string; chosen: Corrections | null },
    started: boolean,
): [Corrections, (changes: Partial<Corrections>) => void] {
    const [made, setMade] = useState<{ of: string; corrections: Corrections } | null>(null);
    if (started) return [chosen ?? asItIs, () => {}];
    const corrections = made?.of === asked_at ? made.corrections : (keptFor(id, asked_at) ?? chosen ?? asItIs);
    const correct = (changes: Partial<Corrections>) => {
        const next = { ...corrections, ...changes };
        setMade({ of: asked_at, corrections: next });
        try {
            sessionStorage.setItem(under(id), JSON.stringify({ of: asked_at, ...next }));
        } catch {
            // They hold for as long as the page is open.
        }
    };
    return [corrections, correct];
}
