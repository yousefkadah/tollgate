import { Form, Link } from '@inertiajs/react';

import Layout from '../../components/Layout';
import { LoopKey, LoopStrip, SwitchTile, Tracker, placeHints, trackerNames } from '../../components/autopilot';
import { Icon, type IconName } from '../../components/icons';
import { Dot } from '../../components/overview';
import { StepStrip, ago, groupOf, groups, whereItIs } from '../../components/progress';
import { selectClass, inputClass } from '../../components/rules/fields';
import { OWN_COMPUTER, agentLabels } from '../../components/rules/summary';
import { ProjectMark, ProjectName } from '../../components/projects/Mark';
import type { ByItself, Provider, RunStatus, RunStep } from '../../types';
import { AgentPicker } from '../Runs/Create';

interface Watch {
    id: number;
    provider: Provider;
    place: string;
    agent: string;
    by: string;
    checked_at: string | null;
    problem: string | null;
}

interface FoundTicket {
    id: number;
    provider: Provider;
    reference: string;
    url: string;
    title: string;
    state: 'waiting' | 'held' | 'started';
    reason: string | null;
    run: { id: number; status: RunStatus; by_itself: boolean } | null;
    at: string;
}

interface ProjectAutopilot {
    id: number;
    name: string;
    can_start: boolean;
    retries: boolean;
    follows: boolean;
    /** Where its pull requests are; null when changes go to a folder. */
    on_host: Provider | null;
    attempts: number | null;
    marked: { labels: string[]; at_once: number } | null;
    rules_problem: string | null;
    /** The organization's rule set this person may change, if any. */
    rule_set: number | null;
    agents: string[];
    trackers: { provider: Provider; place: string | null }[];
    watch: Watch | null;
    tickets: FoundTicket[];
}

interface Started {
    id: number;
    title: string;
    project: string | null;
    project_id: number;
    by_itself: ByItself;
    attempt: number;
    status: RunStatus;
    agent: string;
    at: string;
}

interface Props {
    projects: ProjectAutopilot[];
    started: Started[];
    steps: Record<number, RunStep[]>;
    /** The runs on people's own computers that wait for them. */
    leftAlone: number[];
}

const turnOn = (project: ProjectAutopilot, what: 'retry_checks' | 'start_marked' | 'follow_requests') =>
    project.rule_set === null ? null : `/rule-sets/${project.rule_set}/versions/create?turn_on=${what}`;

export default function Index({ projects, started, steps, leftAlone }: Props) {
    const anyMarked = projects.some((project) => project.marked !== null && project.watch !== null);
    const anyRetries = projects.some((project) => project.retries);
    const anyFollows = projects.some((project) => project.follows && project.on_host !== null);
    const ownComputer = projects.some((project) => project.marked !== null && project.watch?.agent === OWN_COMPUTER);
    return (
        <Layout title="Autopilot">
            <div className="mb-6">
                <h1 className="text-2xl font-semibold">Autopilot</h1>
                <p className="mt-1 max-w-2xl text-muted">
                    What Tollgate starts by itself, once your rules say so. Every change it makes still goes through the
                    same checks, and a person approves it.
                </p>
            </div>

            <section className="mb-8" aria-label="The loop">
                <LoopStrip marked={anyMarked} retries={anyRetries} follows={anyFollows} ownComputer={ownComputer} />
                <LoopKey />
            </section>

            {projects.length === 0 && (
                <p className="rounded-xl border border-dashed border-rule bg-white p-10 text-center text-muted">
                    Add a project first. Then Tollgate can start its marked tickets.
                </p>
            )}

            <div className="space-y-6">
                {projects.map((project) => (
                    <ProjectCard key={project.id} project={project} />
                ))}
            </div>

            {started.length > 0 && (
                <section className="mt-10">
                    <h2 className="mb-3 text-lg font-semibold">Started by itself</h2>
                    <ul className="divide-y divide-rule overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
                        {started.map((run) => {
                            const group = groups.find((g) => g.key === groupOf[run.status])!;
                            const runSteps = steps[run.id] ?? [];
                            return (
                                <li key={run.id}>
                                    <Link
                                        href={`/runs/${run.id}`}
                                        className="grid gap-x-4 gap-y-2 px-4 py-3 hover:bg-paper/60 sm:grid-cols-[1fr_auto] sm:items-center"
                                    >
                                        <span className="flex min-w-0 items-start gap-3">
                                            <span className="mt-1.5">
                                                <Dot color={group.dot} pulse={group.key === 'in_progress'} />
                                            </span>
                                            <span className="min-w-0">
                                                <span className="flex min-w-0 items-center gap-2">
                                                    <span className="truncate font-medium">{run.title}</span>
                                                    <span className="flex shrink-0 items-center gap-1 rounded-full bg-sign/10 px-2 py-0.5 text-xs font-medium text-sign">
                                                        <Icon name={causes[run.by_itself].icon} className="size-3" />
                                                        {causes[run.by_itself].label}
                                                        {run.attempt > 1 && ` · attempt ${run.attempt}`}
                                                    </span>
                                                </span>
                                                <span className="block truncate text-xs text-muted">
                                                    <ProjectName id={run.project_id} name={run.project} /> · #{run.id} ·{' '}
                                                    {agentLabels[run.agent] ?? run.agent} · {ago(run.at)}
                                                </span>
                                            </span>
                                        </span>
                                        <span className="flex flex-col gap-1.5 pl-5.5 sm:items-end sm:pl-0">
                                            <StepStrip steps={runSteps} />
                                            <span className="text-xs font-medium">
                                                {whereItIs(run, runSteps, leftAlone.includes(run.id))}
                                            </span>
                                        </span>
                                    </Link>
                                </li>
                            );
                        })}
                    </ul>
                </section>
            )}
        </Layout>
    );
}

/** Why Tollgate started a run by itself. */
const causes: Record<ByItself, { icon: IconName; label: string }> = {
    marked_ticket: { icon: 'ticket', label: 'Marked ticket' },
    failed_checks: { icon: 'retry', label: 'Tried again' },
    answered_request: { icon: 'branch', label: 'Pull request answered' },
};

function ProjectCard({ project }: { project: ProjectAutopilot }) {
    const attempts = project.attempts ?? 3;
    return (
        <section className="rounded-2xl border border-rule bg-white p-5 shadow-sm">
            <h2 className="flex items-center gap-2 text-lg font-semibold">
                <ProjectMark id={project.id} size="medium" />
                {project.name}
            </h2>
            {project.rules_problem && (
                <p className="mt-3 flex items-start gap-2 rounded-lg bg-stop/10 p-3 text-sm text-stop">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    {project.rules_problem}
                </p>
            )}
            <div className="mt-4 grid gap-3 lg:grid-cols-3">
                <SwitchTile
                    icon="retry"
                    label="Retry failed checks"
                    on={project.retries}
                    detail={
                        project.retries
                            ? `When a required check fails, the agent tries again, told what failed, up to ${attempts} attempts in all.`
                            : 'When a required check fails, the run stops and you are told.'
                    }
                    turnOn={turnOn(project, 'retry_checks')}
                />
                <SwitchTile
                    icon="ticket"
                    label="Start marked tickets"
                    on={project.marked !== null}
                    detail={
                        project.marked
                            ? `Open tickets labelled ${project.marked.labels.map((l) => `“${l}”`).join(' and ')} start by themselves, ${project.marked.at_once === 1 ? 'one at a time' : `${project.marked.at_once} at a time`}.`
                            : 'Every run starts when a person starts it.'
                    }
                    turnOn={turnOn(project, 'start_marked')}
                />
                <SwitchTile
                    icon="branch"
                    label="Follow up on pull requests"
                    on={project.follows}
                    detail={
                        project.on_host === null
                            ? 'Changes to this project go to a folder, so there is no pull request to follow up on.'
                            : project.follows
                              ? `When a check fails there or your team comments on the code, the agent tries again, told so, up to ${attempts} attempts in all. You approve before the pull request changes.`
                              : 'After delivery, failed checks and comments on the pull request wait for you.'
                    }
                    turnOn={project.on_host === null ? null : turnOn(project, 'follow_requests')}
                />
            </div>
            {project.marked && <Watching project={project} />}
        </section>
    );
}

function Watching({ project }: { project: ProjectAutopilot }) {
    const watch = project.watch;
    if (watch) {
        return (
            <div className="mt-5 rounded-xl border border-rule p-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                    <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
                        <Dot color="bg-sign" pulse />
                        <span className="font-medium">Watching</span>
                        <Tracker provider={watch.provider} />
                        <code className="font-mono">{watch.place}</code>
                        <span className="text-muted">
                            · {agentLabels[watch.agent] ?? watch.agent} · in {watch.by}’s name
                            {watch.checked_at ? ` · looked ${ago(watch.checked_at)}` : ''}
                        </span>
                    </p>
                    {project.can_start && (
                        <div className="flex gap-2">
                            <Form action={`/ticket-watches/${watch.id}/checks`} method="post">
                                {({ processing }) => (
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="flex items-center gap-1.5 rounded-lg border border-rule px-3 py-1.5 text-sm hover:border-sign hover:text-sign disabled:opacity-60"
                                    >
                                        <Icon name="retry" className="size-3.5" />
                                        Check now
                                    </button>
                                )}
                            </Form>
                            <Form action={`/ticket-watches/${watch.id}`} method="delete">
                                {({ processing }) => (
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="flex items-center gap-1.5 rounded-lg border border-rule px-3 py-1.5 text-sm hover:border-stop hover:text-stop disabled:opacity-60"
                                    >
                                        <Icon name="stop" className="size-3.5" />
                                        Switch off
                                    </button>
                                )}
                            </Form>
                        </div>
                    )}
                </div>
                {watch.agent === OWN_COMPUTER && (
                    <p className="mt-3 flex items-start gap-2 rounded-lg bg-tint p-3 text-sm">
                        <Icon name="terminal" className="mt-0.5 size-4 shrink-0 text-sign" />
                        Tollgate prepares each run and tells {watch.by}, who opens Claude Code with one command. It
                        waits up to seven days.
                    </p>
                )}
                {watch.problem && (
                    <p className="mt-3 flex items-start gap-2 rounded-lg bg-amber/20 p-3 text-sm">
                        <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                        {watch.problem}
                    </p>
                )}
                <Tickets project={project.id} tickets={project.tickets} />
            </div>
        );
    }
    if (!project.can_start) {
        return <p className="mt-5 text-sm text-muted">Someone who may start runs here can switch it on.</p>;
    }
    if (project.trackers.length === 0) {
        return (
            <p className="mt-5 text-sm">
                <Link href="/integrations" className="font-medium text-sign hover:underline">
                    Connect GitHub, GitLab, Jira or Linear
                </Link>{' '}
                so Tollgate can read the tickets.
            </p>
        );
    }
    return <SwitchOn project={project} />;
}

function SwitchOn({ project }: { project: ProjectAutopilot }) {
    const first = project.trackers[0];
    return (
        <Form
            action="/ticket-watches"
            method="post"
            className="mt-5 rounded-xl border border-dashed border-sign/50 p-4"
        >
            {({ errors, processing }) => (
                <>
                    <input type="hidden" name="project_id" value={project.id} />
                    <p className="mb-3 text-sm font-medium">Where are the tickets?</p>
                    <div className="grid gap-3 sm:grid-cols-[auto_1fr]">
                        <label className="text-sm">
                            <span className="mb-1 block text-xs text-muted">Tracker</span>
                            <select name="provider" defaultValue={first.provider} className={selectClass}>
                                {project.trackers.map((tracker) => (
                                    <option key={tracker.provider} value={tracker.provider}>
                                        {trackerNames[tracker.provider] ?? tracker.provider}
                                    </option>
                                ))}
                            </select>
                        </label>
                        <label className="text-sm">
                            <span className="mb-1 block text-xs text-muted">Where</span>
                            <input
                                name="place"
                                defaultValue={first.place ?? ''}
                                placeholder={placeHints[first.provider]}
                                className={`${inputClass} w-full`}
                            />
                        </label>
                    </div>
                    <fieldset className="mt-4">
                        <legend className="mb-2 text-sm font-medium">Who does the work?</legend>
                        <AgentPicker allowed={project.agents} />
                    </fieldset>
                    {project.agents.includes(OWN_COMPUTER) && (
                        <p className="mt-2 text-xs text-muted">
                            With Claude Code on your computer, Tollgate prepares each run and tells you. It never starts
                            by itself: read the ticket, and then start it on the run’s page or in a terminal. It runs
                            outside the sandbox.
                        </p>
                    )}
                    <button
                        type="submit"
                        disabled={processing}
                        className="mt-4 flex w-full items-center justify-center gap-1.5 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60 sm:w-auto"
                    >
                        <Icon name="autopilot" className="size-4" />
                        Switch on
                    </button>
                    {Object.values(errors).map((error) => (
                        <p key={error} className="mt-2 text-sm text-stop">
                            {error}
                        </p>
                    ))}
                    <p className="mt-3 text-xs text-muted">
                        Runs start in your name, so your budget pays for them, and where the rules say so someone else
                        approves them. Tickets written by people outside your team, or hiding text, wait for you.
                    </p>
                </>
            )}
        </Form>
    );
}

const states = {
    started: { label: 'Started', tone: 'bg-sign text-white', icon: 'runs' },
    waiting: { label: 'Waiting', tone: 'bg-paper text-ink', icon: 'clock' },
    held: { label: 'Needs you', tone: 'bg-amber text-ink', icon: 'people' },
} as const;

function Tickets({ project, tickets }: { project: number; tickets: FoundTicket[] }) {
    if (tickets.length === 0) {
        return <p className="mt-4 text-sm text-muted">No marked tickets found yet.</p>;
    }
    return (
        <ul className="mt-4 divide-y divide-rule">
            {tickets.map((ticket) => {
                const state = states[ticket.state];
                return (
                    <li key={ticket.id} className="flex items-start gap-3 py-3">
                        <span
                            className={`flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-xs font-semibold ${state.tone}`}
                        >
                            <Icon name={state.icon} className="size-3" />
                            {state.label}
                        </span>
                        <span className="min-w-0 flex-1">
                            <span className="block text-sm font-medium break-words">{ticket.title}</span>
                            <span className="block text-xs text-muted">
                                {ticket.url ? (
                                    <a href={ticket.url} target="_blank" rel="noreferrer" className="hover:underline">
                                        {ticket.reference}
                                    </a>
                                ) : (
                                    ticket.reference
                                )}
                                {ticket.reason ? ` · ${ticket.reason}` : ''}
                            </span>
                            {(ticket.run || ticket.state === 'held') && (
                                <span className="mt-1 flex flex-wrap gap-x-4 text-xs font-medium">
                                    {ticket.run && (
                                        <Link href={`/runs/${ticket.run.id}`} className="text-sign hover:underline">
                                            Run #{ticket.run.id}
                                            {ticket.run.by_itself ? '' : ' (a person started it)'}
                                        </Link>
                                    )}
                                    {ticket.state === 'held' && (
                                        <Link
                                            href={`/runs/create?project_id=${project}&provider=${ticket.provider}&reference=${encodeURIComponent(ticket.reference)}`}
                                            className="text-sign hover:underline"
                                        >
                                            Read it and start
                                        </Link>
                                    )}
                                </span>
                            )}
                        </span>
                    </li>
                );
            })}
        </ul>
    );
}
