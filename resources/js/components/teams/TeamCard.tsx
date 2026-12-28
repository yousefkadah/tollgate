import { Link, router } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import type { AgentRun, PartOf, PlannedPart, Team, TeamPlan } from '../../types';
import { Icon } from '../icons';
import { OWN_COMPUTER, dollars } from '../rules/summary';
import { tokens } from '../tokens';
import { Parts } from './Parts';
import { PlanEditor } from './PlanEditor';
import { TestsProof } from './TestsProof';
import { coders, counted, ending, stepsOf } from './plan';

const agents = (coding: number, tests: boolean) =>
    tests ? 'with the tests' : coding === 1 ? 'the agent' : `the ${coding} agents`;

/** The plan of the agents that share a run's task: who does what, and starting it. */
export function TeamCard({
    run,
    team,
    draft,
    onDraft,
}: {
    run: AgentRun;
    team: Team;
    /** The plan as this person changes it, before anything starts. */
    draft: TeamPlan | null;
    onDraft: (draft: TeamPlan | null) => void;
}) {
    const [errors, setErrors] = useState<string[]>([]);
    const waits = run.status === 'awaiting_plan';
    const { led, plan } = team;
    const ended = ending(run, team);
    const own = run.agent === OWN_COMPUTER;
    // The lead's sentence is about its own plan, not about what a person made of it.
    const about = !led
        ? 'Neither can change what the other writes, so nobody grades their own work.'
        : !team.changed && (draft ?? plan)?.summary;

    const start = (choice: { start: 'as_planned' | 'alone' } | { start: 'changed'; plan: TeamPlan }) =>
        router.post(`/runs/${run.id}/team`, choice as never, {
            preserveScroll: true,
            onStart: () => setErrors([]),
            onError: (refused) => setErrors(Object.values(refused)),
            onSuccess: () => onDraft(null),
        });
    const edit = () =>
        onDraft(
            plan
                ? {
                      summary: plan.summary,
                      parts: plan.parts.map(({ title, task, paths, step, tests }) => ({
                          title,
                          task,
                          paths,
                          step,
                          tests,
                      })),
                  }
                : {
                      summary: run.ticket.split('\n')[0].slice(0, 200),
                      parts: run.tests_first ? [testsPart, { ...emptyPart, step: 2 }] : [emptyPart],
                  },
        );

    return (
        <section
            aria-labelledby="team"
            className={`@container mb-6 scroll-mt-20 overflow-hidden rounded-2xl border bg-white shadow-sm ${
                waits && team.can_start ? 'border-amber ring-4 ring-amber/15' : 'border-rule'
            }`}
        >
            <header className="px-4 pt-4 sm:px-5">
                <h2 id="team" className="flex scroll-mt-20 items-center gap-2 text-lg leading-snug font-semibold">
                    <Icon name={led ? 'team' : 'lock'} className="size-5 shrink-0 text-sign" />
                    {heading(run, team, (draft ?? plan)?.parts ?? [])}
                </h2>
                {about && <p className="mt-1 text-sm break-words text-muted">{about}</p>}
                {(ended ?? waits) && (
                    <p className="mt-2 text-sm">
                        {ended ??
                            (plan || draft
                                ? 'The plan says who does what, never what is allowed. Starting it approves no code.'
                                : (team.failure ?? 'The lead’s answer held no plan.'))}
                    </p>
                )}
            </header>

            {team.tests && !draft && (
                <div className="px-4 pt-4 sm:px-5">
                    <TestsProof tests={team.tests} report={run.report} link />
                </div>
            )}

            <div className="p-4 sm:p-5">
                {draft ? (
                    <PlanEditor
                        plan={draft}
                        onChange={(changed) => onDraft({ ...changed, parts: counted(changed.parts) })}
                        most={team.most}
                    />
                ) : plan ? (
                    <Parts parts={plan.parts} agent={run.agent} own={own} open={waits} />
                ) : (
                    !waits && !ended && <p className="text-sm text-muted">The agents come here once there is a plan.</p>
                )}
            </div>

            {errors.length > 0 && (
                <div role="alert" className="border-t border-stop/30 bg-stop/10 px-4 py-3 text-sm text-stop sm:px-5">
                    {errors.map((error) => (
                        <p key={error}>{error}</p>
                    ))}
                </div>
            )}

            {waits && (
                <footer className="flex flex-wrap items-center gap-2 border-t border-rule px-4 py-4 sm:px-5">
                    {!team.can_start ? (
                        <p className="text-sm text-muted">
                            Whoever started the run decides when the agents start. It waits until then.
                        </p>
                    ) : draft ? (
                        <>
                            <Primary onClick={() => start({ start: 'changed', plan: draft })}>
                                Start {agents(coders(draft.parts).length, run.tests_first)}
                            </Primary>
                            <Secondary
                                onClick={() => {
                                    onDraft(null);
                                    setErrors([]);
                                }}
                            >
                                {plan ? 'Keep the lead’s plan' : 'Never mind'}
                            </Secondary>
                        </>
                    ) : (
                        <>
                            {plan && (
                                <Primary onClick={() => start({ start: 'as_planned' })}>
                                    Start {agents(coders(plan.parts).length, run.tests_first)}
                                </Primary>
                            )}
                            <Secondary onClick={edit}>{plan ? 'Change the plan' : 'Write the plan yourself'}</Secondary>
                            <Secondary onClick={() => start({ start: 'alone' })}>
                                {run.tests_first ? 'One agent writes all the code' : 'One agent does it all'}
                            </Secondary>
                        </>
                    )}
                </footer>
            )}

            {!waits && team.started_at && (
                <footer className="flex flex-wrap gap-x-5 gap-y-1 border-t border-rule px-4 py-3 text-xs text-muted sm:px-5">
                    <span>
                        {!led
                            ? 'Started'
                            : team.started_by
                              ? `Started by ${team.started_by}${team.changed ? ', who changed the plan' : ''}`
                              : 'Started by itself, as asked'}{' '}
                        {new Date(team.started_at).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' })}
                    </span>
                    {team.spent_cents > 0 && <span>{dollars(team.spent_cents)} together</span>}
                    {team.plan_tokens > 0 && <span>{tokens(team.plan_tokens)} tokens together</span>}
                    {own && <span>On a personal Claude plan</span>}
                </footer>
            )}
        </section>
    );
}

const emptyPart: PlannedPart = { title: '', task: '', paths: [], step: 1 };

/** Stands for the test writer while a person writes the plan. Tollgate says what it does. */
const testsPart: PlannedPart = { title: 'The tests', task: '', paths: [], step: 1, tests: true };

function heading(run: AgentRun, team: Team, parts: PlannedPart[]): string {
    if (!team.led) {
        if (['failed', 'stopped'].includes(run.status) && run.report === null) return 'It stopped on the way';
        const states = team.plan?.parts.map((part) => part.state) ?? [];
        if (states[1] === 'done') {
            return team.tests?.state === 'none'
                ? 'One agent wrote the code, and no agent wrote tests'
                : 'One agent wrote the tests, another the code';
        }
        return states[0] === 'done' || states[0] === 'kept'
            ? 'The tests are there. Another agent writes the code'
            : 'One agent writes the tests first';
    }
    const count = parts.length;
    if (run.status === 'awaiting_plan') {
        return team.plan
            ? team.can_start
                ? `The plan is ready: ${count === 1 ? 'one agent' : `${count} agents`}`
                : 'The plan waits for whoever started the run'
            : 'The lead found no plan that fits';
    }
    const joined = team.plan !== null && team.joined_steps === stepsOf(team.plan.parts).length;
    if (!joined && ['failed', 'stopped'].includes(run.status)) return 'The team stopped';
    if (count === 0) return 'The lead plans who does what';
    if (count === 1) return 'One agent does the whole task';
    return joined ? `${count} agents made one change` : `${count} agents share this task`;
}

function Primary({ onClick, children }: { onClick: () => void; children: ReactNode }) {
    return (
        <button
            type="button"
            onClick={onClick}
            className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
        >
            <Icon name="runs" className="size-4" />
            {children}
        </button>
    );
}

function Secondary({ onClick, children }: { onClick: () => void; children: ReactNode }) {
    return (
        <button
            type="button"
            onClick={onClick}
            className="flex min-h-10 items-center rounded-lg border border-rule bg-white px-3 py-2 text-sm hover:border-sign hover:text-sign"
        >
            {children}
        </button>
    );
}

/** On an agent's own page: which part of which task it does, and the way back. */
export function PartNote({ part }: { part: PartOf }) {
    return (
        <section
            aria-label="Part of a team"
            className="mb-6 flex flex-wrap items-center gap-x-4 gap-y-3 rounded-xl border border-sign/30 bg-tint/60 p-4 text-sm"
        >
            <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-sign text-white">
                <Icon name={part.tests ? 'lock' : 'team'} className="size-5" />
            </span>
            <div className="min-w-0 flex-1 basis-56">
                <p className="font-medium">
                    Agent {part.number}
                    {part.of && ` of ${part.of}`}
                    {part.title && `: ${part.title}`}
                </p>
                {part.tests ? (
                    <p className="mt-0.5 break-words text-muted">
                        It writes the tests for “{part.task}”, before another agent writes the code. It may change only
                        tests, and whoever writes the code may change none. The approval is for the whole change.
                    </p>
                ) : (
                    <p className="mt-0.5 break-words text-muted">
                        Its part of “{part.task}”. It may change only{' '}
                        <span className="font-mono text-xs">{(part.paths ?? []).join(', ') || 'its own paths'}</span>
                        {part.tested && ', and none of the tests'}. The checks and the approval are for the whole
                        change.
                    </p>
                )}
            </div>
            <Link
                href={`/runs/${part.run}`}
                className="flex shrink-0 items-center gap-1.5 rounded-lg bg-sign px-3 py-2 font-medium text-white hover:bg-sign-deep"
            >
                The whole {part.tested ? 'change' : 'team'}
                <Icon name="arrow" className="size-4" />
            </Link>
        </section>
    );
}
