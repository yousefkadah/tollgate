import type { AgentRun, PartState, PlannedPart, Team, TestsAlone } from '../../types';

/** The plan's steps, each with the places of its parts in the plan. */
export function stepsOf(parts: PlannedPart[]): number[][] {
    const numbers = [...new Set(parts.map((part) => part.step))].sort((a, b) => a - b);
    return numbers.map((step) => parts.flatMap((part, index) => (part.step === step ? [index] : [])));
}

/** The parts that write code. A test writer isn't one of them. */
export const coders = <P extends PlannedPart>(parts: P[]): P[] => parts.filter((part) => !part.tests);

/** Whether an agent's part is done, now or in an earlier attempt. */
export const isDone = (state: PartState) => state === 'done' || state === 'kept';

/** How the run of several agents ended, in plain words, or null while it goes on. */
export function ending(run: Pick<AgentRun, 'status'>, team: Team): string | null {
    const broken = team.plan?.parts.find((part) => part.state === 'failed');
    const who = team.led ? 'the team' : 'the run';
    const parts = team.led ? 'The parts' : 'The tests and the code';
    switch (run.status) {
        case 'failed':
            if (!team.plan) return 'It stopped before there was a plan.';
            if (broken) return `“${broken.title}” didn’t work out, so ${who} stopped and made no change.`;
            return team.joined_steps === stepsOf(team.plan.parts).length
                ? `${parts} became one change, and that change didn’t pass.`
                : `${team.led ? 'The team' : 'The run'} stopped before its parts were one change.`;
        case 'rejected':
            return `${parts} became one change, and your rules refused it.`;
        case 'stopped':
            return `A person stopped ${who}, and every agent with it.`;
        case 'declined':
            return `${team.led ? 'The team' : 'The two agents'} made one change, and a person declined it.`;
        case 'sent_back':
            return team.plan?.parts.some((part) => part.tests)
                ? 'A person sent the change back. The test writer reads their notes first, and then one agent goes on with the code.'
                : 'A person sent the change back. One agent goes on from what the team made.';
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

/** How a check stands on the tests alone and on the whole change. */
export interface Proof {
    name: string;
    /** Whether it passes with the code, once it ran on both together. */
    with: boolean | null;
}

/** The checks that failed on the tests alone, each with what it says of the whole change. */
export function proofs(tests: TestsAlone, report: { checks: { name: string; passed: boolean }[] } | null): Proof[] {
    return tests.checks.map((name) => ({
        name,
        with: report?.checks.find((check) => check.name === name)?.passed ?? null,
    }));
}

/** How good a sign what the tests did is, and what it means in plain words. */
export function verdict(
    tests: TestsAlone,
    found: Proof[],
): { tone: 'now' | 'good' | 'warn'; title: string; text: string } {
    switch (tests.state) {
        case 'trying':
            return {
                tone: 'now',
                title: 'Trying the tests without the code',
                text: 'They should fail now. If they pass already, they prove nothing about this change.',
            };
        case 'asks':
            if (found.some((proof) => proof.with === false)) {
                return {
                    tone: 'warn',
                    title: 'The code doesn’t do what the tests ask for yet',
                    text: 'What failed without the code still fails with it.',
                };
            }
            return found.every((proof) => proof.with)
                ? {
                      tone: 'good',
                      title: 'The tests prove something',
                      text:
                          found.length === 1
                              ? `The check “${found[0].name}” fails without the code and passes with it.`
                              : `${found.length} checks fail without the code and pass with it.`,
                  }
                : {
                      tone: 'now',
                      title: 'The tests fail without the code, as they should',
                      text: 'They ask for something the project doesn’t do yet. Now the code has to do it.',
                  };
        case 'nothing':
            return {
                tone: 'warn',
                title: 'The tests prove nothing about this change',
                text: 'Your checks passed on them before there was any code. That is fine for a tidy-up. For anything new, read the tests closely.',
            };
        case 'none':
            return {
                tone: 'warn',
                title: 'There are no new tests',
                text: 'The test writer wrote none. Read why in what it said.',
            };
        case 'unclear':
            return {
                tone: 'warn',
                title: 'Nobody knows what the tests prove',
                text: 'Your checks didn’t finish on the tests alone.',
            };
        case 'untried':
            return {
                tone: 'warn',
                title: 'The tests weren’t tried without the code',
                text: tests.reason ?? 'So nobody knows whether they ask for anything new.',
            };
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
