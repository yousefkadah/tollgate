import { Link } from '@inertiajs/react';

import Layout, { Section } from '../../components/Layout';
import type { Organization } from '../../types';

interface Spread {
    count: number;
    median_seconds: number | null;
    p90_seconds: number | null;
}

interface Metrics {
    days: number;
    runs: number;
    by_status: Record<string, number>;
    delivered: number;
    time_to_delivery: Spread;
    time_to_merge: Spread;
    merged: number;
    closed_unmerged: number;
    merged_with_other_commits: number;
    review_wait: Spread;
    awaiting_approval: number;
    approvals_by_reviewer: [string, number][];
    scope_rejections: number;
    integrity_blocks: number;
    verification_failures: number;
    self_approvals: number;
    spent_cents: number;
    cost_per_delivered_change_cents: number | null;
    not_measured: string[];
}

interface Props {
    organizations: { organization: Organization; metrics: Metrics }[];
    days: number;
}

function duration(seconds: number | null) {
    if (seconds === null) return '–';
    if (seconds < 60) return `${seconds}s`;
    if (seconds < 3600) return `${Math.round(seconds / 60)}m`;
    if (seconds < 86400) return `${(seconds / 3600).toFixed(1)}h`;
    return `${(seconds / 86400).toFixed(1)}d`;
}

const dollars = (cents: number | null) => (cents === null ? '–' : `$${(cents / 100).toFixed(2)}`);

function Stat({
    label,
    value,
    note,
    alert,
}: {
    label: string;
    value: string | number;
    note?: string;
    alert?: boolean;
}) {
    return (
        <div className={`rounded-lg border bg-white p-4 ${alert ? 'border-stop/60' : 'border-rule'}`}>
            <p className="text-xs text-muted">{label}</p>
            <p className="mt-1 text-2xl font-semibold tabular-nums">{value}</p>
            {note && <p className="mt-1 text-xs text-muted">{note}</p>}
        </div>
    );
}

export default function Index({ organizations, days }: Props) {
    return (
        <Layout title="Metrics">
            <div className="mb-6 flex items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold">Metrics</h1>
                    <p className="mt-1 text-sm text-muted">Runs started in the last {days} days.</p>
                </div>
                <div className="flex gap-2 text-sm">
                    {[7, 30, 90].map((window) => (
                        <Link
                            key={window}
                            href={`/metrics?days=${window}`}
                            className={`rounded border px-3 py-1 ${window === days ? 'border-sign text-sign' : 'border-rule hover:bg-white'}`}
                        >
                            {window} days
                        </Link>
                    ))}
                </div>
            </div>

            {organizations.length === 0 && (
                <p className="rounded border border-dashed border-rule bg-white p-8 text-center text-muted">
                    Metrics are shown to chief engineers, rule approvers and auditors.
                </p>
            )}

            {organizations.map(({ organization, metrics }) => (
                <div key={organization.id} className="mb-10">
                    <Section title={organization.name}>
                        <div className="grid gap-3 md:grid-cols-4">
                            <Stat label="Runs" value={metrics.runs} note={`${metrics.delivered} delivered`} />
                            <Stat
                                label="Time to delivery, median"
                                value={duration(metrics.time_to_delivery.median_seconds)}
                                note={`90th percentile ${duration(metrics.time_to_delivery.p90_seconds)}`}
                            />
                            <Stat
                                label="Time to merge, median"
                                value={duration(metrics.time_to_merge.median_seconds)}
                                note={`90th percentile ${duration(metrics.time_to_merge.p90_seconds)} · ${metrics.merged} merged, ${metrics.closed_unmerged} closed unmerged`}
                            />
                            <Stat
                                label="Wait for review, median"
                                value={duration(metrics.review_wait.median_seconds)}
                                note={`90th percentile ${duration(metrics.review_wait.p90_seconds)}`}
                            />
                            <Stat
                                label="Cost per delivered change"
                                value={dollars(metrics.cost_per_delivered_change_cents)}
                                note={`${dollars(metrics.spent_cents)} spent in all`}
                            />
                            <Stat label="Stopped by scope rules" value={metrics.scope_rejections} />
                            <Stat label="Failed verification" value={metrics.verification_failures} />
                            <Stat label="Integrity blocks" value={metrics.integrity_blocks} />
                            <Stat
                                label="Merged with other commits"
                                value={metrics.merged_with_other_commits}
                                note="Commits added on the code host after delivery, which no one approved in Tollgate"
                                alert={metrics.merged_with_other_commits > 0}
                            />
                            <Stat
                                label="Self-approvals"
                                value={metrics.self_approvals}
                                note="Allowed by the rules, approved by the person who started the run"
                            />
                        </div>
                    </Section>

                    <Section title={`Review load · ${metrics.awaiting_approval} waiting now`}>
                        {metrics.approvals_by_reviewer.length === 0 ? (
                            <p className="rounded border border-dashed border-rule bg-white p-4 text-sm text-muted">
                                No approvals yet.
                            </p>
                        ) : (
                            <ul className="rounded-lg border border-rule bg-white text-sm">
                                {metrics.approvals_by_reviewer.map(([name, count]) => (
                                    <li
                                        key={name}
                                        className="flex justify-between border-b border-rule px-4 py-2 last:border-0"
                                    >
                                        <span>{name}</span>
                                        <span className="tabular-nums">{count}</span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Section>

                    <Section title="Not measured here">
                        <ul className="list-disc space-y-1 rounded-lg border border-rule bg-white py-3 pr-4 pl-8 text-sm text-muted">
                            {metrics.not_measured.map((line) => (
                                <li key={line}>{line}</li>
                            ))}
                        </ul>
                    </Section>
                </div>
            ))}
        </Layout>
    );
}
