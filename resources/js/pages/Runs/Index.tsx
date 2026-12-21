import { Link, usePage, usePoll } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import Layout from '../../components/Layout';
import GuideCard from '../../components/guide';
import { Icon } from '../../components/icons';
import { Logo, agentLogos } from '../../components/logos';
import { Dot, FilterTabs, StatTile } from '../../components/overview';
import { type RunGroup, StepStrip, ago, groupOf, groups, whereItIs } from '../../components/progress';
import type { AgentRun, Project, RunStep, SharedProps } from '../../types';

interface Summary {
    in_progress: number;
    awaiting_approval: number;
    done_this_week: number;
    stopped_this_week: number;
}

interface Props {
    runs: AgentRun[];
    projects: Project[];
    steps: Record<number, RunStep[]>;
    summary: Summary;
    /** The organization this person may add a project to here, if there is one. */
    addProject: number | null;
}

const tiles: { group: RunGroup; value: (summary: Summary) => number; note: string }[] = [
    { group: 'in_progress', value: (summary) => summary.in_progress, note: 'Queued, running or delivering now' },
    { group: 'awaiting_approval', value: (summary) => summary.awaiting_approval, note: 'Each waits for a person' },
    { group: 'done', value: (summary) => summary.done_this_week, note: 'Delivered or finished this week' },
    {
        group: 'stopped',
        value: (summary) => summary.stopped_this_week,
        note: 'Stopped by a rule, a failure or a person this week',
    },
];

/** How often the list refreshes while a run is in progress. */
const REFRESH_MS = 4000;

export default function Index({ runs, projects, steps, summary, addProject }: Props) {
    const { guide, helper } = usePage<SharedProps>().props;
    const [filter, setFilter] = useState<RunGroup | 'all'>('all');
    const projectName = (id: number) => projects.find((p) => p.id === id)?.name ?? `#${id}`;
    const live = runs.some((run) => groupOf[run.status] === 'in_progress');
    const { start, stop } = usePoll(REFRESH_MS, { only: ['runs', 'steps', 'summary', 'guide'] }, { autoStart: false });
    useEffect(() => {
        if (live) start();
        else stop();
        return stop;
    }, [live, start, stop]);

    const shown = filter === 'all' ? runs : runs.filter((run) => groupOf[run.status] === filter);
    const listed = (group: RunGroup) => runs.filter((run) => groupOf[run.status] === group).length;

    return (
        <Layout title="Runs">
            <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
                <div className="flex items-center gap-3">
                    <h1 className="text-2xl font-semibold">Runs</h1>
                    {live && (
                        <span className="flex items-center gap-1.5 rounded-full bg-live/15 px-2.5 py-0.5 text-xs font-medium text-live-deep">
                            <Dot color="bg-live" pulse size="size-2" />
                            Live
                        </span>
                    )}
                </div>
                <div className="flex flex-wrap gap-2">
                    {addProject !== null && !(guide && projects.length === 0) && (
                        <Link
                            href={`/organizations/${addProject}/projects/create`}
                            className={`flex items-center gap-1.5 rounded-md px-4 py-2 text-sm font-medium shadow-sm ${projects.length === 0 ? 'bg-sign text-white hover:bg-sign-deep' : 'border border-rule bg-white hover:border-sign hover:text-sign'}`}
                        >
                            <Icon name="folder" />
                            Add a project
                        </Link>
                    )}
                    {(projects.length > 0 || addProject === null) && (
                        <Link
                            href="/runs/create"
                            className="flex items-center gap-1.5 rounded-md bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                        >
                            <Icon name="plus" />
                            Start a run
                        </Link>
                    )}
                </div>
            </div>

            {guide && <GuideCard guide={guide} helper={helper} />}

            <div
                className={`mb-6 grid gap-3 sm:grid-cols-2 lg:grid-cols-4 ${guide && runs.length === 0 ? 'hidden' : ''}`}
            >
                {tiles.map((tile) => {
                    const group = groups.find((g) => g.key === tile.group)!;
                    const active = filter === tile.group;
                    return (
                        <StatTile
                            key={tile.group}
                            icon={group.icon}
                            color={group.dot}
                            label={group.label}
                            value={tile.value(summary)}
                            note={tile.note}
                            active={active}
                            onClick={() => setFilter(active ? 'all' : tile.group)}
                        />
                    );
                })}
            </div>

            {runs.length === 0 && guide ? null : runs.length === 0 && projects.length === 0 && addProject !== null ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-10 text-center text-muted">
                    Add the first repository agents may work on, then give one a task.
                </p>
            ) : runs.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-10 text-center text-muted">
                    No runs yet. Start one here, with <code className="font-mono">laravel tollgate:run</code>, or with{' '}
                    <code className="font-mono">POST /api/runs</code>.
                </p>
            ) : (
                <>
                    <FilterTabs
                        tabs={[
                            { key: 'all' as const, label: 'All', count: runs.length },
                            ...groups.map((g) => ({ key: g.key, label: g.label, count: listed(g.key) })),
                        ]}
                        value={filter}
                        onChange={setFilter}
                    />

                    {shown.length === 0 ? (
                        <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-sm text-muted">
                            No runs here among the latest {runs.length}.
                        </p>
                    ) : (
                        <ul className="divide-y divide-rule overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
                            {shown.map((run) => {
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
                                                        <span className="truncate font-medium">
                                                            {run.ticket_source?.title ?? run.ticket}
                                                        </span>
                                                        {run.attempt > 1 && (
                                                            <span className="flex shrink-0 items-center gap-1 rounded-full bg-amber/25 px-2 py-0.5 text-xs font-medium">
                                                                <Icon name="reverted" className="size-3" />
                                                                Attempt {run.attempt}
                                                            </span>
                                                        )}
                                                    </span>
                                                    <span className="block truncate text-xs text-muted">
                                                        #{run.id} · {projectName(run.project_id)} · {run.mode} ·{' '}
                                                        {agentLogos[run.agent] && (
                                                            <Logo
                                                                service={agentLogos[run.agent]}
                                                                name={run.agent}
                                                                bare
                                                                size="mr-1 size-3.5 align-[-3px]"
                                                            />
                                                        )}
                                                        {run.agent} · {ago(run.created_at)}
                                                    </span>
                                                </span>
                                            </span>
                                            <span className="flex flex-col gap-1.5 pl-5.5 sm:items-end sm:pl-0">
                                                <StepStrip steps={runSteps} />
                                                <span className="text-xs font-medium">
                                                    <span className="sr-only">{group.label}: </span>
                                                    {whereItIs(run, runSteps)}
                                                </span>
                                            </span>
                                        </Link>
                                    </li>
                                );
                            })}
                        </ul>
                    )}
                </>
            )}
        </Layout>
    );
}
