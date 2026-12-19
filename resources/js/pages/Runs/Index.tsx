import { Link, usePoll } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import Layout from '../../components/Layout';
import { type RunGroup, StepStrip, ago, groupOf, groups, whereItIs } from '../../components/progress';
import type { AgentRun, Project, RunStep } from '../../types';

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
}

const tiles: { group: RunGroup; value: (summary: Summary) => number; note: string }[] = [
    { group: 'in_progress', value: (summary) => summary.in_progress, note: 'Queued, running or delivering now' },
    { group: 'awaiting_approval', value: (summary) => summary.awaiting_approval, note: 'Each waits for a person' },
    { group: 'done', value: (summary) => summary.done_this_week, note: 'Delivered or finished this week' },
    {
        group: 'stopped',
        value: (summary) => summary.stopped_this_week,
        note: 'Stopped by a rule or a failure this week',
    },
];

/** How often the list refreshes while a run is in progress. */
const REFRESH_MS = 4000;

export default function Index({ runs, projects, steps, summary }: Props) {
    const [filter, setFilter] = useState<RunGroup | 'all'>('all');
    const projectName = (id: number) => projects.find((p) => p.id === id)?.name ?? `#${id}`;
    const live = runs.some((run) => groupOf[run.status] === 'in_progress');
    const { start, stop } = usePoll(REFRESH_MS, { only: ['runs', 'steps', 'summary'] }, { autoStart: false });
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
                        <span className="flex items-center gap-1.5 rounded-full bg-sign/10 px-2.5 py-0.5 text-xs font-medium text-sign-deep">
                            <span className="relative flex size-2">
                                <span className="absolute inline-flex size-full animate-ping rounded-full bg-sign opacity-60" />
                                <span className="relative inline-flex size-2 rounded-full bg-sign" />
                            </span>
                            Live
                        </span>
                    )}
                </div>
                <Link
                    href="/runs/create"
                    className="rounded-md bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                >
                    Start a run
                </Link>
            </div>

            <div className="mb-6 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                {tiles.map((tile) => {
                    const group = groups.find((g) => g.key === tile.group)!;
                    const active = filter === tile.group;
                    return (
                        <button
                            key={tile.group}
                            type="button"
                            onClick={() => setFilter(active ? 'all' : tile.group)}
                            aria-pressed={active}
                            className={`flex flex-col items-start rounded-xl border bg-white p-4 text-left shadow-sm transition hover:shadow ${
                                active ? 'border-sign ring-2 ring-sign/20' : 'border-rule'
                            }`}
                        >
                            <span className="flex items-center gap-2 text-xs text-muted">
                                <span
                                    className={`flex size-5 items-center justify-center rounded-full text-[0.7rem] text-white ${group.dot} ${
                                        group.key === 'awaiting_approval' ? 'text-ink' : ''
                                    }`}
                                    aria-hidden="true"
                                >
                                    {group.icon}
                                </span>
                                {group.label}
                            </span>
                            <span className="mt-2 block text-3xl font-semibold">{tile.value(summary)}</span>
                            <span className="mt-1 block text-xs text-muted">{tile.note}</span>
                        </button>
                    );
                })}
            </div>

            {runs.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-10 text-center text-muted">
                    No runs yet. Start one here, with <code className="font-mono">laravel tollgate:run</code>, or with{' '}
                    <code className="font-mono">POST /api/runs</code>.
                </p>
            ) : (
                <>
                    <div className="mb-3 flex flex-wrap gap-1 rounded-lg border border-rule bg-white p-1 text-sm sm:inline-flex">
                        {[
                            { key: 'all' as const, label: 'All', count: runs.length },
                            ...groups.map((g) => ({ ...g, count: listed(g.key) })),
                        ].map((tab) => (
                            <button
                                key={tab.key}
                                type="button"
                                onClick={() => setFilter(tab.key)}
                                aria-pressed={filter === tab.key}
                                className={`rounded-md px-3 py-1.5 ${filter === tab.key ? 'bg-sign text-white' : 'text-muted hover:bg-paper hover:text-ink'}`}
                            >
                                {tab.label}
                                <span
                                    className={`ml-1.5 tabular-nums ${filter === tab.key ? 'text-white/80' : 'text-muted'}`}
                                >
                                    {tab.count}
                                </span>
                            </button>
                        ))}
                    </div>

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
                                                <span
                                                    className="relative mt-1.5 flex size-2.5 shrink-0"
                                                    aria-hidden="true"
                                                >
                                                    {group.key === 'in_progress' && (
                                                        <span className="absolute inline-flex size-full animate-ping rounded-full bg-sign opacity-60" />
                                                    )}
                                                    <span
                                                        className={`relative inline-flex size-2.5 rounded-full ${group.dot}`}
                                                    />
                                                </span>
                                                <span className="min-w-0">
                                                    <span className="block truncate font-medium">
                                                        {run.ticket_source?.title ?? run.ticket}
                                                    </span>
                                                    <span className="block truncate text-xs text-muted">
                                                        #{run.id} · {projectName(run.project_id)} · {run.mode} ·{' '}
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
