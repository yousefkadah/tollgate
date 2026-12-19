import { Link } from '@inertiajs/react';

import Layout, { Section } from '../../components/Layout';
import { kindLabels, minutes, signalName } from '../../components/proposals';
import type { ImprovementKind, Organization, Provider } from '../../types';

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

interface ProposalOutcomes {
    after_days: number;
    kinds: {
        kind: ImprovementKind;
        proposed: number;
        started: number;
        dismissed: number;
        merged: number;
        came_back: number;
        stayed_away: number;
    }[];
    came_back: {
        improvement_id: number;
        run_id: number | null;
        kind: ImprovementKind;
        provider: Provider;
        reference: string;
        title: string;
        came_back_at: string | null;
        resolve_minutes_before: number | null;
        resolve_minutes_after: number | null;
    }[];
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
    proposals: ProposalOutcomes;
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
    swatch,
}: {
    label: string;
    value: string | number;
    note?: string;
    alert?: boolean;
    /** The color of the part of a bar this figure counts. */
    swatch?: string;
}) {
    return (
        <div className={`rounded-lg border bg-white p-4 ${alert ? 'border-stop/60' : 'border-rule'}`}>
            <p className="flex items-center gap-1.5 text-xs text-muted">
                {swatch && <Swatch color={swatch} />}
                {label}
            </p>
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

type KindOutcome = ProposalOutcomes['kinds'][number];

/** What became of the proposals of one kind, as parts of one whole, done first. */
const stages = [
    {
        key: 'stayed',
        label: 'Stayed away',
        icon: '✓',
        color: '#00573d',
        count: (kind: KindOutcome) => kind.stayed_away,
    },
    {
        key: 'back',
        label: 'Came back',
        icon: '↺',
        color: '#f2b705',
        count: (kind: KindOutcome) => kind.came_back,
    },
    {
        key: 'due',
        label: 'Merged, follow-up due',
        icon: '',
        color: '#1a7a58',
        count: (kind: KindOutcome) => kind.merged - kind.came_back - kind.stayed_away,
    },
    {
        key: 'started',
        label: 'Started, not merged',
        icon: '',
        color: '#3f9a78',
        count: (kind: KindOutcome) => kind.started - kind.merged,
    },
    {
        key: 'waiting',
        label: 'Waiting for a person',
        icon: '',
        color: '#7fbfa5',
        count: (kind: KindOutcome) => kind.proposed - kind.started - kind.dismissed,
    },
    {
        key: 'dismissed',
        label: 'Dismissed',
        icon: '',
        color: '#c2c8c4',
        count: (kind: KindOutcome) => kind.dismissed,
    },
] as const;

function Swatch({ color }: { color: string }) {
    return <span className="inline-block size-2.5 shrink-0 rounded-full" style={{ backgroundColor: color }} />;
}

/** One kind's proposals as a thin bar of parts, each part's name, count and share on hover. */
function StageBar({ kind }: { kind: KindOutcome }) {
    const parts = stages.map((stage) => ({ ...stage, value: stage.count(kind) })).filter((part) => part.value > 0);
    const described = parts.map((part) => `${part.value} ${part.label.toLowerCase()}`).join(', ');
    if (kind.proposed === 0) {
        return <div className="h-2 rounded-full bg-paper" aria-label="No proposals" />;
    }
    return (
        <div className="flex gap-0.5" role="img" aria-label={`${kindLabels[kind.kind]}s: ${described}`}>
            {parts.map((part, index) => (
                <div
                    key={part.key}
                    tabIndex={0}
                    className="group relative py-1.5 outline-none"
                    style={{ flexGrow: part.value, flexBasis: 0 }}
                >
                    <div
                        className={`h-2 ${index === 0 ? 'rounded-l-full' : ''} ${index === parts.length - 1 ? 'rounded-r-full' : ''}`}
                        style={{ backgroundColor: part.color }}
                    />
                    <div className="pointer-events-none absolute bottom-full left-1/2 z-10 mb-1 hidden -translate-x-1/2 rounded-md bg-ink px-2.5 py-1.5 text-xs whitespace-nowrap text-white shadow-lg group-hover:block group-focus:block">
                        {part.label}: {part.value} of {kind.proposed} ({share(part.value, kind.proposed)})
                    </div>
                </div>
            ))}
        </div>
    );
}

/** Minutes to resolve before and after the merge, as two bars on one scale. */
function ResolveTimes({ before, after }: { before: number; after: number }) {
    const longest = Math.max(before, after, 1);
    return (
        <div className="mt-2 grid max-w-sm grid-cols-[4.5rem_1fr_auto] items-center gap-x-2 gap-y-1 text-xs">
            <span className="text-muted">First time</span>
            <div className="h-1.5 rounded-r-full bg-[#c2c8c4]" style={{ width: `${(before * 100) / longest}%` }} />
            <span className="tabular-nums">{minutes(before)}</span>
            <span className="text-muted">Since</span>
            <div className="h-1.5 rounded-r-full bg-[#00573d]" style={{ width: `${(after * 100) / longest}%` }} />
            <span className="tabular-nums">{minutes(after)}</span>
        </div>
    );
}

function Proposals({ proposals, days }: { proposals: ProposalOutcomes; days: number }) {
    const total = (count: (kind: KindOutcome) => number) => proposals.kinds.reduce((sum, kind) => sum + count(kind), 0);
    const followed = total((kind) => kind.came_back + kind.stayed_away);
    return (
        <Section title="Whether proposals helped">
            <p className="mb-4 text-sm text-muted">
                What became of the proposals made from production signals in the last {days} days.{' '}
                {proposals.after_days} days after a change merges, Tollgate asks the source once whether the signal came
                back. Not seen again isn&apos;t proof of a fix.
            </p>
            <div className="mb-4 grid gap-3 sm:grid-cols-4">
                <Stat label="Proposed" value={total((kind) => kind.proposed)} />
                <Stat
                    label="In progress"
                    value={total((kind) => kind.proposed - kind.dismissed - kind.came_back - kind.stayed_away)}
                    note="Not started, started, or merged and due a follow-up"
                />
                <Stat
                    label="Stayed away"
                    swatch={stages[0].color}
                    value={total((kind) => kind.stayed_away)}
                    note={
                        followed === 0
                            ? 'None followed up yet'
                            : `${share(
                                  total((kind) => kind.stayed_away),
                                  followed,
                              )} of those followed up`
                    }
                />
                <Stat
                    label="Came back"
                    value={total((kind) => kind.came_back)}
                    swatch={stages[1].color}
                    note="Seen again after the merge"
                />
            </div>
            <div className="rounded-lg border border-rule bg-white">
                <ul className="flex flex-wrap gap-x-4 gap-y-1 border-b border-rule px-4 py-3 text-xs text-muted">
                    {stages.map((stage) => (
                        <li key={stage.key} className="flex items-center gap-1.5">
                            <Swatch color={stage.color} />
                            {stage.icon && <span aria-hidden="true">{stage.icon}</span>}
                            {stage.label}
                        </li>
                    ))}
                </ul>
                {proposals.kinds.map((kind) => {
                    const figures = stages
                        .map((stage) => ({ stage, value: stage.count(kind) }))
                        .filter(({ value }) => value > 0);
                    return (
                        <div key={kind.kind} className="border-b border-rule px-4 py-3 last:border-0">
                            <div className="flex items-baseline justify-between gap-4">
                                <span className="font-medium">{kindLabels[kind.kind]}s</span>
                                <span className="text-sm text-muted">
                                    {kind.proposed === 0 ? 'None proposed' : `${kind.proposed} proposed`}
                                </span>
                            </div>
                            <StageBar kind={kind} />
                            {figures.length > 0 && (
                                <p className="text-xs text-muted">
                                    {figures
                                        .map(({ stage, value }) => `${value} ${stage.label.toLowerCase()}`)
                                        .join(' · ')}
                                </p>
                            )}
                        </div>
                    );
                })}
            </div>
            <details className="mt-2 text-sm">
                <summary className="cursor-pointer text-muted hover:text-ink">Show the numbers as a table</summary>
                <table className="mt-2 w-full rounded-lg border border-rule bg-white">
                    <thead className="text-left text-xs text-muted">
                        <tr className="border-b border-rule">
                            <th className="px-3 py-2 font-normal">Kind</th>
                            <th className="px-3 py-2 text-right font-normal">Proposed</th>
                            <th className="px-3 py-2 text-right font-normal">Dismissed</th>
                            <th className="px-3 py-2 text-right font-normal">Started</th>
                            <th className="px-3 py-2 text-right font-normal">Merged</th>
                            <th className="px-3 py-2 text-right font-normal">Came back</th>
                            <th className="px-3 py-2 text-right font-normal">Stayed away</th>
                        </tr>
                    </thead>
                    <tbody className="tabular-nums">
                        {proposals.kinds.map((kind) => (
                            <tr key={kind.kind} className="border-b border-rule last:border-0">
                                <td className="px-3 py-2">{kindLabels[kind.kind]}s</td>
                                <td className="px-3 py-2 text-right">{kind.proposed}</td>
                                <td className="px-3 py-2 text-right">{kind.dismissed}</td>
                                <td className="px-3 py-2 text-right">{kind.started}</td>
                                <td className="px-3 py-2 text-right">{kind.merged}</td>
                                <td className="px-3 py-2 text-right">{kind.came_back}</td>
                                <td className="px-3 py-2 text-right">{kind.stayed_away}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </details>
            {proposals.came_back.length > 0 && (
                <>
                    <h3 className="mt-5 mb-2 text-sm font-medium">Signals that came back</h3>
                    <ul className="space-y-2">
                        {proposals.came_back.map((signal) => (
                            <li
                                key={signal.improvement_id}
                                className="flex gap-3 rounded-lg border border-rule bg-white px-4 py-3 text-sm"
                            >
                                <span
                                    className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full bg-amber/20 text-ink"
                                    aria-hidden="true"
                                >
                                    ↺
                                </span>
                                <div className="min-w-0 flex-1">
                                    <div className="flex flex-wrap items-baseline justify-between gap-x-4">
                                        <Link
                                            href={`/improvements/${signal.improvement_id}`}
                                            className="font-medium text-sign hover:underline"
                                        >
                                            {kindLabels[signal.kind]} for{' '}
                                            {signalName(signal.provider, signal.reference)}
                                        </Link>
                                        {signal.came_back_at && (
                                            <span className="text-xs text-muted">
                                                came back {new Date(signal.came_back_at).toLocaleDateString()}
                                            </span>
                                        )}
                                    </div>
                                    <p className="truncate text-xs text-muted">{signal.title}</p>
                                    {signal.resolve_minutes_before !== null &&
                                        signal.resolve_minutes_after !== null && (
                                            <ResolveTimes
                                                before={signal.resolve_minutes_before}
                                                after={signal.resolve_minutes_after}
                                            />
                                        )}
                                </div>
                            </li>
                        ))}
                    </ul>
                </>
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

                    <Proposals proposals={metrics.proposals} days={days} />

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
