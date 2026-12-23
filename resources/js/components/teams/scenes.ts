import type { AgentRun, PartState, PlannedPart, RunStep, Team } from '../../types';

/** How one place in a team's picture stands. `you` waits for a person. */
export type Mark = 'idle' | 'now' | 'you' | 'done' | 'bad';

/** A team's picture at one moment. */
export interface Drawn {
    lead: Mark;
    /** The plan, between the lead and the first agents. */
    plan: Mark;
    /** Each part, in the order the plan has them. */
    parts: PartState[];
    /** Where each step's parts are put together. The last one makes the whole change. */
    joins: Mark[];
    checks: Mark;
    person: Mark;
}

export type Scene =
    | { at: 'lead' }
    | { at: 'plan' }
    | { at: 'step'; step: number }
    | { at: 'join' }
    | { at: 'checks' }
    | { at: 'person' };

/** The plan's steps, each with the places of its parts in the plan. */
export function stepsOf(parts: PlannedPart[]): number[][] {
    const numbers = [...new Set(parts.map((part) => part.step))].sort((a, b) => a - b);
    return numbers.map((step) => parts.flatMap((part, index) => (part.step === step ? [index] : [])));
}

/** What happens, in order, to a task that a team shares. */
export function scenesOf(parts: PlannedPart[]): Scene[] {
    return [
        { at: 'lead' },
        { at: 'plan' },
        ...stepsOf(parts).map((_, index): Scene => ({ at: 'step', step: index })),
        { at: 'join' },
        { at: 'checks' },
        { at: 'person' },
    ];
}

/** The picture while `scene` happens and everything before it went well. */
export function during(scene: Scene, parts: PlannedPart[]): Drawn {
    const steps = stepsOf(parts);
    const order = scenesOf(parts);
    const now = order.findIndex((one) => one.at === scene.at && ('step' in one ? one.step : 0) === stepIn(scene));
    const mark = (at: Scene['at'], here: Mark = 'now'): Mark => {
        const place = order.findIndex((one) => one.at === at);
        return place < now ? 'done' : place === now ? here : 'idle';
    };
    const first = order.findIndex((one) => one.at === 'step');
    const reached = (step: number) => now - (first + step);
    return {
        lead: mark('lead'),
        plan: mark('plan', 'you'),
        parts: parts.map((_, index) => {
            const step = steps.findIndex((places) => places.includes(index));
            return reached(step) > 0 ? 'done' : reached(step) === 0 ? 'working' : 'later';
        }),
        joins: steps.map((_, step) => (step === steps.length - 1 ? mark('join') : reached(step) > 0 ? 'done' : 'idle')),
        checks: mark('checks'),
        person: mark('person', 'you'),
    };
}

const stepIn = (scene: Scene) => ('step' in scene ? scene.step : 0);

/** The picture as the run stands. */
export function standing(run: Pick<AgentRun, 'status'>, team: Team, steps: RunStep[]): Drawn {
    const parts = team.plan?.parts ?? [];
    const at = (key: string) => steps.find((step) => step.key === key)?.state ?? 'waiting';
    const mark = (key: string, here: Mark = 'now'): Mark =>
        ({ done: 'done', current: here, failed: 'bad', waiting: 'idle' })[at(key)] as Mark;
    const planned = team.plan !== null || team.failure !== null;
    const stopped = at('sealed') === 'failed' || at('plan') === 'failed';
    const joined = (step: number): Mark => (step < team.joined_steps ? 'done' : 'idle');
    return {
        lead: planned ? 'done' : stopped ? 'bad' : 'now',
        plan: at('plan') === 'done' ? 'done' : planned ? (stopped ? 'bad' : 'you') : 'idle',
        parts: parts.map((part) => part.state),
        joins: stepsOf(parts).map((_, step, all) => {
            if (step < all.length - 1 || joined(step) === 'idle') return joined(step);
            // The whole change goes through the gate.
            return at('scope') === 'waiting' ? 'now' : mark('scope');
        }),
        checks: mark('verified'),
        person:
            at('approved') === 'waiting'
                ? mark('finished')
                : mark('approved', run.status === 'awaiting_approval' ? 'you' : 'now'),
    };
}

/** The scene the picture has got to, for playing up to it. */
export function reached(drawn: Drawn, parts: PlannedPart[]): number {
    const scenes = scenesOf(parts);
    const steps = stepsOf(parts);
    const begun = (scene: Scene) =>
        scene.at === 'step'
            ? steps[scene.step].some((index) => drawn.parts[index] !== 'later')
            : scene.at === 'join'
              ? (drawn.joins.at(-1) ?? 'idle') !== 'idle'
              : drawn[scene.at] !== 'idle';
    const last = scenes.findLastIndex(begun);
    return Math.max(0, last);
}

const agents = (count: number) => (count === 1 ? 'One agent works' : `${count} agents work at the same time`);

/** What `scene` is about, in plain words. */
export function says(scene: Scene, parts: PlannedPart[], asked: { see_first: boolean; delivers: boolean }): string {
    switch (scene.at) {
        case 'lead':
            return 'The lead reads the code and plans who does what. It can change nothing.';
        case 'plan':
            return asked.see_first
                ? 'A person reads the plan, changes what they like, and starts it. That approves no code.'
                : 'The agents start by themselves, as whoever started the run asked.';
        case 'step': {
            const count = stepsOf(parts)[scene.step].length;
            const own = count === 1 ? 'in its own sealed copy' : 'each in its own sealed copy';
            return scene.step === 0
                ? `${agents(count)}, ${own}. Every file outside its part is locked.`
                : `${agents(count)}, ${own} that holds what the agents before made.`;
        }
        case 'join':
            return 'Tollgate puts the parts together into one change, and holds all of it to your rules.';
        case 'checks':
            return 'A clean sandbox no agent touched runs your checks on the whole change.';
        case 'person':
            return asked.delivers
                ? 'One change, one approval. Nothing is delivered before it.'
                : 'One change to read. Nothing is delivered from a run like this.';
    }
}

/** How a team's run ended, in plain words, or null while it goes on. */
export function ending(run: Pick<AgentRun, 'status'>, team: Team): string | null {
    const broken = team.plan?.parts.find((part) => part.state === 'failed');
    switch (run.status) {
        case 'failed':
            if (!team.plan) return 'It stopped before there was a plan.';
            if (broken) return `“${broken.title}” didn’t work out, so the team stopped and made no change.`;
            return team.joined_steps === stepsOf(team.plan.parts).length
                ? 'The parts became one change, and that change didn’t pass.'
                : 'The team stopped before its parts were one change.';
        case 'rejected':
            return 'The parts became one change, and your rules refused it.';
        case 'stopped':
            return 'A person stopped the team, and every agent with it.';
        case 'declined':
            return 'The team made one change, and a person declined it.';
        case 'sent_back':
            return 'A person sent the change back. One agent goes on from what the team made.';
        case 'delivered':
            return 'One change, approved and delivered.';
        case 'completed':
            return 'One change, checked and ready to read.';
        case 'blocked':
            return 'The change wasn’t delivered.';
        default:
            return null;
    }
}

/** The plan after one part goes, its steps counted from 1 again. */
export function without(parts: PlannedPart[], index: number): PlannedPart[] {
    return counted(parts.filter((_, place) => place !== index));
}

/** The same parts with their steps counted from 1, whatever they were called. */
export function counted<P extends PlannedPart>(parts: P[]): P[] {
    const numbers = [...new Set(parts.map((part) => part.step))].sort((a, b) => a - b);
    return parts.map((part) => ({ ...part, step: numbers.indexOf(part.step) + 1 }));
}
