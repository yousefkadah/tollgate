import { Link, router } from '@inertiajs/react';
import { type ReactNode, useEffect, useState } from 'react';

import type { AgentRun, PartOf, PlannedPart, RunStep, Team, TeamPart, TeamPlan } from '../../types';
import { Icon } from '../icons';
import { MapButton } from '../map/RunMap';
import { OWN_COMPUTER, dollars } from '../rules/summary';
import { tokens } from '../tokens';
import { Picture, partSays } from './Picture';
import { PlanEditor } from './PlanEditor';
import { TestsProof } from './TestsProof';
import { coders, counted, during, ending, reached, says, scenesOf, standing, stepsOf } from './scenes';

/** How long each scene shows while the team is played. */
const PLAY_MS = 2600;

const agents = (coding: number, tests: boolean) =>
    tests ? 'with the tests' : coding === 1 ? 'the agent' : `the ${coding} agents`;

/** The team that shares a run's task: its plan, who is at what, and how it becomes one change. */
export function TeamCard({
    run,
    team,
    steps,
    you,
    live,
    terminal,
}: {
    run: AgentRun;
    team: Team;
    steps: RunStep[];
    /** Whether the change's approval is this person's to give. */
    you: boolean;
    live: boolean;
    /** Whose terminal the next agents wait for, if they wait for one. */
    terminal: 'yours' | 'theirs' | null;
}) {
    const [draft, setDraft] = useState<TeamPlan | null>(null);
    const [scene, setScene] = useState<number | null>(null);
    const [selected, setSelected] = useState<number | null>(null);
    const [errors, setErrors] = useState<string[]>([]);

    const waits = run.status === 'awaiting_plan';
    const editing = waits && team.can_start ? draft : null;
    const parts: (PlannedPart & Partial<TeamPart>)[] = editing?.parts ?? team.plan?.parts ?? [];
    const { led } = team;
    const now = editing ? during({ at: 'plan' }, parts) : standing(run, team, steps);
    const scenes = scenesOf(parts, led);
    const here = reached(now, parts, led);
    // A plan that waits plays to the end, to show what starting it does.
    const last = waits ? scenes.length - 1 : here;
    const played = scene === null ? null : scenes[Math.min(scene, scenes.length - 1)];
    const own = run.agent === OWN_COMPUTER;
    const part = selected === null ? undefined : parts[selected];

    useEffect(() => {
        if (scene === null) return;
        const timer = setTimeout(() => setScene(scene < last ? scene + 1 : null), PLAY_MS);
        return () => clearTimeout(timer);
    }, [scene, last]);

    const start = (choice: { start: 'as_planned' | 'alone' } | { start: 'changed'; plan: TeamPlan }) =>
        router.post(`/runs/${run.id}/team`, choice as never, {
            preserveScroll: true,
            onStart: () => setErrors([]),
            onError: (refused) => setErrors(Object.values(refused)),
            onSuccess: () => {
                setDraft(null);
                setScene(null);
            },
        });
    const edit = () => {
        setScene(null);
        setDraft(
            team.plan
                ? {
                      summary: team.plan.summary,
                      parts: team.plan.parts.map(({ title, task, paths, step, tests }) => ({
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
    };

    return (
        <section
            aria-labelledby="team"
            className={`@container mb-6 scroll-mt-20 overflow-hidden rounded-2xl border bg-white shadow-sm ${
                waits && team.can_start ? 'border-amber ring-4 ring-amber/15' : 'border-rule'
            }`}
        >
            <header className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 px-4 pt-4 sm:px-5">
                <div className="min-w-0 flex-1 basis-64">
                    <h2 id="team" className="flex items-center gap-2 text-lg leading-snug font-semibold">
                        <Icon name={led ? 'team' : 'lock'} className="size-5 shrink-0 text-sign" />
                        {heading(run, team, parts)}
                    </h2>
                    {led ? (
                        (editing ?? team.plan)?.summary && (
                            <p className="mt-1 text-sm text-muted">{(editing ?? team.plan)?.summary}</p>
                        )
                    ) : (
                        <p className="mt-1 text-sm text-muted">
                            Neither can change what the other writes, so nobody grades their own work.
                        </p>
                    )}
                </div>
                <div className="flex items-center gap-2">
                    {live && scene === null && (
                        <span className="flex items-center gap-1.5 rounded-full bg-live/15 px-2.5 py-1 text-xs font-medium text-live-deep">
                            <span className="size-2 rounded-full bg-live motion-safe:animate-pulse" />
                            Live
                        </span>
                    )}
                    {parts.length > 0 && last > 0 && (
                        <MapButton
                            icon={scene === null ? 'retry' : 'stop'}
                            onClick={() => setScene(scene === null ? 0 : null)}
                        >
                            {scene !== null ? 'Stop playing' : waits ? 'See how it will go' : 'Play from the start'}
                        </MapButton>
                    )}
                </div>
            </header>

            <Picture
                drawn={played ? during(played, parts, led) : now}
                parts={parts}
                led={led}
                tests={played ? null : (team.tests?.state ?? null)}
                agent={run.agent}
                own={own}
                person={{
                    name: you ? 'You' : 'A person',
                    note: run.mode === 'build' ? 'Approve once' : 'Read it',
                }}
                selected={selected}
                onSelect={(index) => {
                    setScene(null);
                    setSelected(selected === index && scene === null ? null : index);
                }}
            />

            {team.tests && !played && !editing && (
                <div className="px-4 pb-4 sm:px-5">
                    <TestsProof tests={team.tests} report={run.report} link />
                </div>
            )}

            <div className="border-t border-rule bg-paper/40 px-4 py-3 sm:px-5" aria-live="polite">
                {played ? (
                    <p className="flex items-start gap-2.5 text-sm">
                        <span className="shrink-0 rounded-full bg-tint px-2 py-0.5 text-xs font-semibold text-sign tabular-nums">
                            {Math.min(scene ?? 0, scenes.length - 1) + 1} of {last + 1}
                        </span>
                        {says(played, parts, { see_first: team.see_first, delivers: run.mode === 'build' })}
                    </p>
                ) : part && !editing ? (
                    <PartDetails part={part as TeamPart} own={own} onClose={() => setSelected(null)} />
                ) : waits ? (
                    <p className="text-sm">
                        {team.plan || editing
                            ? 'The plan says who does what, never what is allowed. Starting it approves no code.'
                            : (team.failure ?? 'The lead’s answer held no plan.')}
                    </p>
                ) : (
                    <p className="text-sm">
                        {ending(run, team) ??
                            says(scenes[here], parts, {
                                see_first: team.see_first,
                                delivers: run.mode === 'build',
                            })}
                    </p>
                )}
            </div>

            {terminal && !played && (
                <div className="flex flex-wrap items-center gap-x-4 gap-y-3 border-t border-amber/50 bg-amber/15 px-4 py-3 sm:px-5">
                    <Icon name="terminal" className="size-5 shrink-0" />
                    <p className="min-w-0 flex-1 basis-56 text-sm">
                        <span className="block font-medium">
                            {terminal === 'yours'
                                ? 'It waits for your terminal'
                                : 'It waits for the terminal of whoever started the run'}
                        </span>
                        {led
                            ? 'One command plans, runs every agent and hands the change over'
                            : 'One command has the tests written, and then opens Claude Code for the code'}
                        , on {terminal === 'yours' ? 'your' : 'their'} own Claude plan.
                    </p>
                    {terminal === 'yours' && (
                        <a
                            href="#own-computer"
                            className="flex min-h-10 items-center rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                        >
                            Show the command
                        </a>
                    )}
                </div>
            )}

            {editing && (
                <div className="border-t border-rule bg-paper/40 p-4 sm:px-5">
                    <PlanEditor
                        plan={editing}
                        onChange={(plan) => setDraft({ ...plan, parts: counted(plan.parts) })}
                        most={team.most}
                        selected={selected}
                    />
                </div>
            )}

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
                    ) : editing ? (
                        <>
                            <Primary onClick={() => start({ start: 'changed', plan: editing })}>
                                Start {agents(coders(editing.parts).length, run.tests_first)}
                            </Primary>
                            <Secondary
                                onClick={() => {
                                    setDraft(null);
                                    setErrors([]);
                                }}
                            >
                                {team.plan ? 'Keep the lead’s plan' : 'Never mind'}
                            </Secondary>
                        </>
                    ) : (
                        <>
                            {team.plan && (
                                <Primary onClick={() => start({ start: 'as_planned' })}>
                                    Start {agents(coders(team.plan.parts).length, run.tests_first)}
                                </Primary>
                            )}
                            <Secondary onClick={edit}>
                                {team.plan ? 'Change the plan' : 'Write the plan yourself'}
                            </Secondary>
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

/** One agent's part: what it was asked, what it may change, and what it said when it was done. */
function PartDetails({ part, own, onClose }: { part: TeamPart; own: boolean; onClose: () => void }) {
    return (
        <div className="text-sm">
            <div className="flex items-start justify-between gap-3">
                <div className="min-w-0">
                    <h3 className="font-semibold break-words">{part.title}</h3>
                    <p className="text-xs text-muted">{partSays(part, part.state, own)}</p>
                </div>
                <button
                    type="button"
                    onClick={onClose}
                    aria-label="Close"
                    className="flex size-9 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-white hover:text-ink"
                >
                    <Icon name="close" className="size-4" />
                </button>
            </div>
            {part.failure && <p className="mt-2 rounded-lg bg-stop/10 px-3 py-2 text-stop">{part.failure}</p>}
            <div className="mt-3 grid gap-4 @3xl:grid-cols-2">
                <div>
                    <p className="text-xs text-muted">What it is asked to do</p>
                    <p className="mt-1 max-h-60 overflow-y-auto break-words whitespace-pre-wrap">{part.task}</p>
                    <p className="mt-3 text-xs text-muted">
                        {part.tests ? 'The only places it may write to' : 'The only files it may change'}
                    </p>
                    <ul className="mt-1 flex flex-wrap gap-1.5">
                        {part.paths.map((path) => (
                            <li
                                key={path}
                                className="rounded-md bg-white px-2 py-0.5 font-mono text-xs ring-1 ring-rule"
                            >
                                {path}
                            </li>
                        ))}
                    </ul>
                </div>
                {part.said && (
                    <div>
                        <p className="text-xs text-muted">What it said when it was done</p>
                        <p className="mt-1 max-h-72 overflow-y-auto rounded-lg border border-rule bg-white p-3 break-words whitespace-pre-wrap">
                            {part.said}
                        </p>
                    </div>
                )}
            </div>
            {part.run && (
                <Link
                    href={`/runs/${part.run}`}
                    className="mt-3 inline-flex items-center gap-1 font-medium text-sign hover:underline"
                >
                    Everything this agent did
                    <Icon name="arrow" className="size-4" />
                </Link>
            )}
        </div>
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
