import { brief } from '../checks/words';
import type { StepperItem } from '../progress';

/** One thing the steps tried, in their own words. */
export interface Thing {
    did: string;
    got: string;
    should: string;
    /** Whether that is right, if they said so. */
    right: boolean | null;
}

/** What came out when the steps ran once. */
export interface Tried {
    came: 'right' | 'bug' | 'cant_tell';
    /** Why nobody can say what came out, if so. “They” are the steps. */
    trouble: string | null;
    seconds: number;
    things: Thing[];
    /** How many more things they told of. */
    left_out: number;
    /** The end of all they printed. */
    printed: string;
}

/** How far a proof is that is being made. */
export interface Making {
    doing: 'writing' | 'old_code' | 'new_code';
    /** Whether the first steps were no use, and these are others. */
    again: boolean;
    /** How long it has been doing that. */
    seconds: number;
}

/** The same steps on the code before a run's change and with it, or why there are none. */
export interface Proof {
    by: string;
    at: string;
    verdict: 'gone' | 'still_there' | 'unclear' | 'not_shown' | null;
    /** Why there are no steps, if the last try gave none. */
    no_proof: string | null;
    /** Why they don't say whether the bug is gone. “They” are the steps. */
    trouble: string | null;
    shows: string | null;
    not_checked: string | null;
    script: string | null;
    isolated: boolean | null;
    before: Tried | null;
    /** Null as well when the bug didn't show on the old code, so that the new one wasn't tried. */
    after: Tried | null;
}

/** What a run's page knows of proofs of its change. */
export interface RunProof {
    /** The one that stands, if there is one. */
    stands: Proof | null;
    /** One that says the opposite, if there is one. */
    another: Proof | null;
    reads_like_a_bug: boolean;
    /** What the reader types to have their own Claude Code make one. */
    command: string | null;
    making: Making | null;
}

export type Tone = 'good' | 'bad' | 'warn' | 'quiet';

/** What a proof comes to in plain words. */
export function verdict({ verdict: came, no_proof, trouble }: Proof): { tone: Tone; title: string; text: string } {
    switch (came) {
        case 'gone':
            return {
                tone: 'good',
                title: 'The bug is gone',
                text: 'It shows on the old code, and not on the new.',
            };
        case 'still_there':
            return {
                tone: 'bad',
                title: 'The bug is still there',
                text: 'It shows on the old code, and on the new as well.',
            };
        case 'unclear':
            return {
                tone: 'warn',
                title: 'Nobody can tell whether the bug is gone',
                text: `The steps show it on the old code. On the new, ${within(trouble)}`,
            };
        case 'not_shown':
            return {
                tone: 'quiet',
                title: 'The steps didn’t show the bug',
                text: `${trouble ?? ''} So they say nothing about this change, and it wasn’t tried.`.trim(),
            };
        case null:
            return {
                tone: 'quiet',
                title: 'The bug couldn’t be shown',
                text: `${sentence(no_proof ?? 'nobody said why')} That says nothing about this change.`,
            };
    }
}

/** `trouble` as the rest of a sentence. */
const within = (trouble: string | null) =>
    trouble === null ? 'they came to no answer.' : trouble.charAt(0).toLowerCase() + trouble.slice(1);

/** `why` as a sentence of its own. */
export function sentence(why: string): string {
    const text = why.charAt(0).toUpperCase() + why.slice(1);
    return /[.!?…]$/.test(text) ? text : `${text}.`;
}

/** One thing the steps tried, on both. */
export interface Row {
    old: Thing | null;
    new: Thing | null;
}

/** What was tried on the old code and on the new, side by side. */
export function rows(before: Thing[], after: Thing[]): Row[] {
    const left = [...after];
    const all: Row[] = before.map((thing) => {
        const at = left.findIndex(({ did }) => did === thing.did);
        return { old: thing, new: at < 0 ? null : left.splice(at, 1)[0] };
    });
    // The same script ran twice. If its words differ, by a made-up number for example, the order
    // tells which is which, as long as nothing is missing.
    const alone = all.filter((row) => row.new === null);
    if (alone.length === left.length) {
        for (const row of alone) row.new = left.shift() ?? null;
    }
    return [...all, ...left.map((thing) => ({ old: null, new: thing }))];
}

/** How many rows are shown before the ones that say little are folded. */
const MOST = 6;

/** The rows to show, and the ones that were right all along, which can be folded when there are many. */
export function sorted(all: Row[]): { shown: Row[]; right: Row[] } {
    if (all.length <= MOST) return { shown: all, right: [] };
    const fine = (row: Row) => row.old?.right === true && row.new?.right === true;
    return { shown: all.filter((row) => !fine(row)), right: all.filter(fine) };
}

/** What is done now for a proof that is being made. */
export function headline({ doing, again }: Making): string {
    if (doing === 'old_code') return 'The steps run on the old code';
    if (doing === 'new_code') return 'The bug showed. The steps run on the new code now';
    return again ? 'The first steps were no use, so Claude writes others' : 'Claude writes steps that show the bug';
}

const STAGES = [
    { doing: 'writing', label: 'Write the steps', detail: 'From the task and the old code' },
    { doing: 'old_code', label: 'Old code', detail: 'Here the bug should show' },
    { doing: 'new_code', label: 'New code', detail: 'Here it should be gone' },
] as const;

/** The three stages of a proof, as far as it is. */
export function stages({ doing }: Making): StepperItem[] {
    const now = STAGES.findIndex((stage) => stage.doing === doing);
    return STAGES.map(({ label, detail }, index) => ({
        label,
        detail,
        state: index < now ? 'done' : index === now ? 'current' : 'waiting',
    }));
}

/** How long the steps took. */
export const took = (seconds: number) => (seconds < 1 ? 'under a second' : brief(seconds));

/** What a proof looks like, for whoever hasn't seen one. It is made up. */
export const example: { old: Tried; new: Tried } = {
    old: tried('bug', [
        { did: 'Opened the list of orders', got: 'An error page', should: 'The two orders', right: false },
        { did: 'Opened one order', got: 'The order', should: 'The order', right: true },
    ]),
    new: tried('right', [
        { did: 'Opened the list of orders', got: 'The two orders', should: 'The two orders', right: true },
        { did: 'Opened one order', got: 'The order', should: 'The order', right: true },
    ]),
};

function tried(came: Tried['came'], things: Thing[]): Tried {
    return { came, trouble: null, seconds: 0, things, left_out: 0, printed: '' };
}
