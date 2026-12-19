import { Link } from '@inertiajs/react';

import Layout, { Section } from '../../components/Layout';
import type { Organization } from '../../types';

interface Spread {
    count: number;
    median_seconds: number | null;
    p90_seconds: number | null;
}

interface BandOutcome {
    band: 'low' | 'medium' | 'high' | 'unscored';
    audited: number;
    kept: number;
    reworked: number;
    reverted: number;
}

interface Calibration {
    after_days: number;
    bands: BandOutcome[];
    factors: { factor: string; audited: number; not_kept: number }[];
    not_kept: {
        run_id: number;
        ticket: string;
        score: number | null;
        band: string;
        fate: 'reworked' | 'reverted';
        paths: string[];
        audited_at: string | null;
    }[];
    signal: string | null;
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
    audits: Calibration;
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

const share = (part: number, whole: number) => (whole === 0 ? '–' : `${Math.round((part * 100) / whole)}%`);

const bandNames = { low: 'Low risk', medium: 'Medium risk', high: 'High risk', unscored: 'Not scored' } as const;

function Audits({ audits, days }: { audits: Calibration; days: number }) {
    const audited = audits.bands.reduce((sum, band) => sum + band.audited, 0);
    return (
        <Section title="What became of merged changes">
            <p className="mb-3 text-sm text-muted">
                Each merged change is read on its branch {audits.after_days} days after the merge: kept if every file is
                as it was approved, reverted if every file is back as before, reworked otherwise. {audited} audited in
                the last {days} days. A band needs 10 audited changes before it is compared with another.
            </p>
            {audits.signal && (
                <div className="mb-3 rounded border border-amber/60 bg-amber/10 px-4 py-3 text-sm">
                    <p>{audits.signal}</p>
                    <p className="mt-1">
                        <Link href="/rule-sets" className="font-medium text-sign hover:underline">
                            Propose a rule change
                        </Link>
                        . Audits only report: the rules change only when someone proposes and approves a new version.
                    </p>
                </div>
            )}
            <div className="grid gap-3 md:grid-cols-2">
                <table className="w-full rounded-lg border border-rule bg-white text-sm">
                    <thead className="text-left text-xs text-muted">
                        <tr className="border-b border-rule">
                            <th className="px-3 py-2 font-normal">Band</th>
                            <th className="px-3 py-2 text-right font-normal">Audited</th>
                            <th className="px-3 py-2 text-right font-normal">Kept</th>
                            <th className="px-3 py-2 text-right font-normal">Reworked</th>
                            <th className="px-3 py-2 text-right font-normal">Reverted</th>
                            <th className="px-3 py-2 text-right font-normal">Not kept</th>
                        </tr>
                    </thead>
                    <tbody className="tabular-nums">
                        {audits.bands.map((band) => (
                            <tr key={band.band} className="border-b border-rule last:border-0">
                                <td className="px-3 py-2">{bandNames[band.band]}</td>
                                <td className="px-3 py-2 text-right">{band.audited}</td>
                                <td className="px-3 py-2 text-right">{band.kept}</td>
                                <td className="px-3 py-2 text-right">{band.reworked}</td>
                                <td className="px-3 py-2 text-right">{band.reverted}</td>
                                <td className="px-3 py-2 text-right">
                                    {share(band.reworked + band.reverted, band.audited)}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
                <table className="w-full rounded-lg border border-rule bg-white text-sm">
                    <thead className="text-left text-xs text-muted">
                        <tr className="border-b border-rule">
                            <th className="px-3 py-2 font-normal">Risk factor</th>
                            <th className="px-3 py-2 text-right font-normal">Audited</th>
                            <th className="px-3 py-2 text-right font-normal">Not kept</th>
                        </tr>
                    </thead>
                    <tbody className="tabular-nums">
                        {audits.factors.length === 0 && (
                            <tr>
                                <td colSpan={3} className="px-3 py-2 text-muted">
                                    No audited change had a score yet.
                                </td>
                            </tr>
                        )}
                        {audits.factors.map((factor) => (
                            <tr key={factor.factor} className="border-b border-rule last:border-0">
                                <td className="px-3 py-2 font-mono text-xs">{factor.factor}</td>
                                <td className="px-3 py-2 text-right">{factor.audited}</td>
                                <td className="px-3 py-2 text-right">
                                    {factor.not_kept} ({share(factor.not_kept, factor.audited)})
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
            {audits.not_kept.length > 0 && (
                <ul className="mt-3 rounded-lg border border-rule bg-white text-sm">
                    {audits.not_kept.map((change) => (
                        <li key={change.run_id} className="border-b border-rule px-4 py-2 last:border-0">
                            <Link href={`/runs/${change.run_id}`} className="font-medium text-sign hover:underline">
                                {change.ticket}
                            </Link>{' '}
                            <span className="text-muted">
                                {change.fate} · {bandNames[change.band as BandOutcome['band']] ?? change.band}
                                {change.score !== null && `, score ${change.score}`}
                            </span>
                            <p className="font-mono text-xs text-muted">{change.paths.join(', ')}</p>
                        </li>
                    ))}
                </ul>
            )}
        </Section>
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

                    <Audits audits={metrics.audits} days={days} />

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
