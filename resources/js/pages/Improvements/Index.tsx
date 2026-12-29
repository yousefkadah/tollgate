import { Link } from '@inertiajs/react';
import { useState } from 'react';

import Layout from '../../components/Layout';
import { Icon, type IconName } from '../../components/icons';
import { Logo } from '../../components/logos';
import { Dot, FilterTabs, StatTile } from '../../components/overview';
import { StepStrip, ago } from '../../components/progress';
import { kindLabels, signalName } from '../../components/proposals';
import { ProjectName } from '../../components/projects/Mark';
import { useChoice } from '../../components/projects/choice';
import type {
    ImprovementKind,
    ImprovementOutcome,
    ImprovementState,
    Provider,
    RunStatus,
    RunStep,
    StepState,
} from '../../types';

interface Listed {
    id: number;
    project: string | null;
    project_id: number;
    kind: ImprovementKind;
    provider: Provider;
    reference: string;
    title: string;
    state: ImprovementState;
    hidden: number;
    agent_run_id: number | null;
    run_status: RunStatus | null;
    merged: boolean;
    outcome: ImprovementOutcome | null;
    created_at: string;
}

type Group = 'waiting' | 'in_progress' | 'merged' | 'closed';

const stopped: (RunStatus | null)[] = ['rejected', 'failed', 'blocked', 'stopped'];

/** Where a proposal stands, for the tiles and tabs. */
function groupOf(improvement: Listed): Group {
    if (improvement.state === 'proposed') return 'waiting';
    if (improvement.state === 'dismissed' || stopped.includes(improvement.run_status)) return 'closed';
    return improvement.merged ? 'merged' : 'in_progress';
}

const groups: { key: Group; label: string; icon: IconName; color: string; note: string }[] = [
    {
        key: 'waiting',
        label: 'Waiting for a person',
        icon: 'waiting',
        color: 'bg-amber',
        note: 'Read one and start or dismiss it',
    },
    { key: 'in_progress', label: 'In progress', icon: 'progress', color: 'bg-live', note: 'Started, not merged yet' },
    { key: 'merged', label: 'Merged', icon: 'merged', color: 'bg-sign', note: 'Followed up two weeks after merging' },
    {
        key: 'closed',
        label: 'Dismissed or stopped',
        icon: 'stop',
        color: 'bg-stop',
        note: 'Dismissed, or its run stopped',
    },
];

/** A proposal's way from proposed to followed up, for the strip on its row. */
function stepsOf(improvement: Listed): (RunStep & { warn?: boolean })[] {
    const started = improvement.state === 'started';
    const runStopped = stopped.includes(improvement.run_status);
    const step = (key: string, label: string, state: StepState): RunStep => ({ key, label, state, at: null });
    return [
        step('proposed', 'Proposed', 'done'),
        step('started', 'Started', started ? 'done' : improvement.state === 'dismissed' ? 'failed' : 'current'),
        step('merged', 'Merged', improvement.merged ? 'done' : runStopped ? 'failed' : started ? 'current' : 'waiting'),
        {
            ...step(
                'followed_up',
                'Followed up',
                improvement.outcome ? 'done' : improvement.merged ? 'current' : 'waiting',
            ),
            warn: improvement.outcome === 'came_back',
        },
    ];
}

/** Where a proposal is now, in a few words. */
function whereItIs(improvement: Listed): { text: string; tone: string } {
    if (improvement.outcome === 'came_back') return { text: '↺ Came back', tone: 'text-ink' };
    if (improvement.outcome === 'stayed_away') return { text: '✓ Stayed away', tone: 'text-sign-deep' };
    if (improvement.state === 'proposed') return { text: 'Waiting for a person', tone: 'text-ink' };
    if (improvement.state === 'dismissed') return { text: 'Dismissed', tone: 'text-muted' };
    if (stopped.includes(improvement.run_status)) return { text: 'Run stopped', tone: 'text-stop' };
    if (improvement.merged) return { text: 'Merged, follow-up due', tone: 'text-ink' };
    if (improvement.run_status === 'awaiting_approval') return { text: 'Run waiting for approval', tone: 'text-ink' };
    if (improvement.run_status === 'awaiting_plan') return { text: 'Its plan waits for a person', tone: 'text-ink' };
    if (improvement.run_status === 'delivered') return { text: 'Delivered, not merged', tone: 'text-ink' };
    return { text: 'Run in progress', tone: 'text-ink' };
}

const kindStyles: Record<ImprovementKind, string> = {
    test: 'bg-live/15 text-live-deep',
    alert: 'bg-amber/25 text-ink',
    doc: 'bg-paper text-ink border border-rule',
};

export default function Index({
    improvements,
    mayChoose,
}: {
    improvements: Listed[];
    /** Whether this person may say what these projects hear from. */
    mayChoose: boolean;
}) {
    const { project: narrowed } = useChoice();
    const [filter, setFilter] = useState<Group | 'all'>('all');
    const [kind, setKind] = useState<ImprovementKind | 'all'>('all');
    const count = (group: Group) => improvements.filter((improvement) => groupOf(improvement) === group).length;
    const merged = improvements.filter((improvement) => improvement.merged);
    const cameBack = merged.filter((improvement) => improvement.outcome === 'came_back').length;
    const stayedAway = merged.filter((improvement) => improvement.outcome === 'stayed_away').length;
    const shown = improvements.filter(
        (improvement) =>
            (filter === 'all' || groupOf(improvement) === filter) && (kind === 'all' || improvement.kind === kind),
    );
    const kinds = (Object.keys(kindLabels) as ImprovementKind[]).filter((k) =>
        improvements.some((improvement) => improvement.kind === k),
    );

    return (
        <Layout title="Proposals">
            <h1 className="mb-2 text-2xl font-semibold">Proposals</h1>
            <p className="mb-6 max-w-3xl text-sm text-muted">
                Improvements Tollgate proposes from production signals: a regression test for an error Sentry resolved,
                an alert for an incident a person reported in PagerDuty, and a runbook for an incident monitoring raised
                or a Datadog monitor that fired. Nothing runs until someone reads a proposal and starts it, and the run
                goes through the same rules, checks and approvals as any other, changing only the paths the rules give
                that kind of proposal.
            </p>
            {improvements.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-10 text-center text-muted">
                    No proposals {narrowed && `for ${narrowed.name} `}yet. {narrowed ? 'Its' : 'A project’s'} page says
                    what it hears from in production, and what is still missing.
                    {mayChoose && (
                        <Link
                            href={narrowed ? `/projects/${narrowed.id}/edit#signals` : '/projects'}
                            className="mx-auto mt-4 flex w-fit items-center gap-2 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name="folder" />
                            {narrowed ? `Open ${narrowed.name}` : 'Choose a project'}
                        </Link>
                    )}
                </p>
            ) : (
                <>
                    <div className="mb-6 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                        {groups.map((group) => {
                            const active = filter === group.key;
                            return (
                                <StatTile
                                    key={group.key}
                                    icon={group.icon}
                                    color={group.color}
                                    label={group.label}
                                    value={count(group.key)}
                                    note={
                                        group.key === 'merged' && cameBack + stayedAway > 0
                                            ? `${stayedAway} stayed away, ${cameBack} came back`
                                            : group.note
                                    }
                                    active={active}
                                    onClick={() => setFilter(active ? 'all' : group.key)}
                                />
                            );
                        })}
                    </div>

                    <div className="flex flex-wrap items-start justify-between gap-3">
                        <FilterTabs
                            tabs={[
                                { key: 'all' as const, label: 'All', count: improvements.length },
                                ...groups.map((g) => ({ key: g.key, label: g.label, count: count(g.key) })),
                            ]}
                            value={filter}
                            onChange={setFilter}
                        />
                        {kinds.length > 1 && (
                            <FilterTabs
                                tabs={[
                                    { key: 'all' as const, label: 'Every kind', count: improvements.length },
                                    ...kinds.map((k) => ({
                                        key: k,
                                        label: kindLabels[k],
                                        count: improvements.filter((improvement) => improvement.kind === k).length,
                                    })),
                                ]}
                                value={kind}
                                onChange={setKind}
                            />
                        )}
                    </div>

                    {shown.length === 0 ? (
                        <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-sm text-muted">
                            No proposals here among the latest {improvements.length}.
                        </p>
                    ) : (
                        <ul className="divide-y divide-rule overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
                            {shown.map((improvement) => {
                                const group = groups.find((g) => g.key === groupOf(improvement))!;
                                const where = whereItIs(improvement);
                                return (
                                    <li key={improvement.id}>
                                        <Link
                                            href={`/improvements/${improvement.id}`}
                                            className="grid gap-x-4 gap-y-2 px-4 py-3 hover:bg-paper/60 sm:grid-cols-[1fr_auto] sm:items-center"
                                        >
                                            <span className="flex min-w-0 items-start gap-3">
                                                <span className="mt-1.5">
                                                    <Dot
                                                        color={group.color}
                                                        pulse={group.key === 'in_progress' || group.key === 'waiting'}
                                                    />
                                                </span>
                                                <span className="min-w-0">
                                                    <span className="flex flex-wrap items-center gap-2">
                                                        <span
                                                            className={`rounded px-1.5 py-0.5 text-xs font-medium ${kindStyles[improvement.kind]}`}
                                                        >
                                                            {kindLabels[improvement.kind]}
                                                        </span>
                                                        <span className="truncate font-medium">
                                                            {improvement.title}
                                                        </span>
                                                        {improvement.hidden > 0 && (
                                                            <span className="rounded bg-stop/10 px-1.5 py-0.5 text-xs whitespace-nowrap text-stop">
                                                                hidden text
                                                            </span>
                                                        )}
                                                    </span>
                                                    <span className="mt-0.5 block truncate text-xs text-muted">
                                                        <Logo
                                                            service={improvement.provider}
                                                            name={improvement.provider}
                                                            bare
                                                            size="mr-1.5 size-3.5 align-[-3px]"
                                                        />
                                                        {signalName(improvement.provider, improvement.reference)} ·{' '}
                                                        <ProjectName
                                                            id={improvement.project_id}
                                                            name={improvement.project}
                                                        />
                                                        {improvement.agent_run_id &&
                                                            ` · run #${improvement.agent_run_id}`}{' '}
                                                        · {ago(improvement.created_at)}
                                                    </span>
                                                </span>
                                            </span>
                                            <span className="flex flex-col gap-1.5 pl-5.5 sm:items-end sm:pl-0">
                                                <StepStrip steps={stepsOf(improvement)} />
                                                <span className={`text-xs font-medium ${where.tone}`}>
                                                    <span className="sr-only">{group.label}: </span>
                                                    {where.text}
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
