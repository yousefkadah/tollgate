import { Link } from '@inertiajs/react';

import Layout, { Section } from '../../components/Layout';
import { Icon, type IconName } from '../../components/icons';
import { StatTile } from '../../components/overview';
import { groupOf, groups } from '../../components/progress';
import { kindLabels, minutes, signalName } from '../../components/proposals';
import type { ImprovementKind, Organization, Provider, RunStatus } from '../../types';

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

interface Part {
    key: string;
    label: string;
    value: number;
    /** A background class, such as `bg-sign`, or a color for `style`. */
    fill: string;
}

const fillStyle = (fill: string) => (fill.startsWith('#') ? { backgroundColor: fill } : undefined);
const fillClass = (fill: string) => (fill.startsWith('#') ? '' : fill);

/** Parts of a whole as one thin bar, each part's name, count and share on hover or focus. */
function PartsBar({ parts, total, label }: { parts: Part[]; total: number; label: string }) {
    const shown = parts.filter((part) => part.value > 0);
    if (total === 0 || shown.length === 0) {
        return <div className="my-1 h-2.5 rounded-full bg-paper" role="img" aria-label={`${label}: none`} />;
    }
    return (
        <div
            className="flex gap-0.5"
            role="img"
            aria-label={`${label}: ${shown.map((part) => `${part.value} ${part.label.toLowerCase()}`).join(', ')}`}
        >
            {shown.map((part, index) => (
                <div
                    key={part.key}
                    tabIndex={0}
                    className="group relative py-1 outline-none"
                    style={{ flexGrow: part.value, flexBasis: 0 }}
                >
                    <div
                        className={`h-2.5 ${fillClass(part.fill)} ${index === 0 ? 'rounded-l-full' : ''} ${
                            index === shown.length - 1 ? 'rounded-r-full' : ''
                        }`}
                        style={fillStyle(part.fill)}
                    />
                    <div className="pointer-events-none absolute bottom-full left-1/2 z-10 mb-1 hidden -translate-x-1/2 rounded-md bg-ink px-2.5 py-1.5 text-xs whitespace-nowrap text-white shadow-lg group-hover:block group-focus:block">
                        {part.label}: {part.value} of {total} ({share(part.value, total)})
                    </div>
                </div>
            ))}
        </div>
    );
}

/** What each colour in a bar stands for, with its count when given. */
function Legend({ parts }: { parts: (Omit<Part, 'value'> & { value?: number; icon?: IconName | null })[] }) {
    return (
        <ul className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
            {parts.map((part) => (
                <li key={part.key} className="flex items-center gap-1.5">
                    <span
                        className={`inline-block size-2.5 shrink-0 rounded-full ${fillClass(part.fill)}`}
                        style={fillStyle(part.fill)}
                        aria-hidden="true"
                    />
                    {part.icon && <Icon name={part.icon} className="size-3" />}
                    {part.label}
                    {part.value !== undefined && (
                        <span className="font-medium text-ink tabular-nums">{part.value}</span>
                    )}
                </li>
            ))}
        </ul>
    );
}

/** The runs started in the window, by what a person needs to know about them. */
function RunsByStatus({ byStatus, total }: { byStatus: Record<string, number>; total: number }) {
    const parts = groups.map((group) => ({
        key: group.key,
        label: group.label,
        fill: group.dot,
        value: Object.entries(byStatus)
            .filter(([status]) => groupOf[status as RunStatus] === group.key)
            .reduce((sum, [, count]) => sum + count, 0),
    }));
    return (
        <div className="rounded-xl border border-rule bg-white p-4 shadow-sm">
            <div className="mb-2 flex items-baseline justify-between gap-4">
                <p className="text-sm font-medium">Where the runs are now</p>
                <p className="text-xs text-muted">{total} started</p>
            </div>
            <PartsBar parts={parts} total={total} label="Runs" />
            <div className="mt-2">
                <Legend parts={parts} />
            </div>
        </div>
    );
}

/** Counts of what the guardrails stopped or let through, red only where it needs a look. */
function Guardrails({ metrics }: { metrics: Metrics }) {
    const items: { icon: IconName; label: string; value: number; note: string; serious?: boolean }[] = [
        {
            icon: 'guard',
            label: 'Stopped by scope rules',
            value: metrics.scope_rejections,
            note: 'Runs the scope check stopped',
        },
        {
            icon: 'stop',
            label: 'Failed verification',
            value: metrics.verification_failures,
            note: 'Verifications whose required checks failed',
        },
        {
            icon: 'blocked',
            label: 'Integrity blocks',
            value: metrics.integrity_blocks,
            note: 'Runs stopped because stored artifacts changed after approval',
        },
        {
            icon: 'warning',
            label: 'Merged with other commits',
            value: metrics.merged_with_other_commits,
            note: 'Commits added on the code host after delivery, which no one approved in Tollgate',
            serious: true,
        },
        {
            icon: 'people',
            label: 'Self-approvals',
            value: metrics.self_approvals,
            note: 'Allowed by the rules, approved by the person who started the run',
        },
    ];
    return (
        <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-5">
            {items.map((item) => {
                const alarm = item.serious && item.value > 0;
                return (
                    <li
                        key={item.label}
                        className={`flex flex-col rounded-xl border bg-white p-4 shadow-sm ${alarm ? 'border-stop/60 ring-2 ring-stop/10' : 'border-rule'}`}
                    >
                        <span className="flex items-center gap-2 text-xs text-muted">
                            <span
                                className={`flex size-6 items-center justify-center rounded-full ${
                                    alarm ? 'bg-stop text-white' : 'bg-tint text-sign'
                                }`}
                                aria-hidden="true"
                            >
                                <Icon name={item.icon} className="size-3.5" />
                            </span>
                            {item.label}
                        </span>
                        <span className={`mt-2 text-2xl font-semibold tabular-nums ${alarm ? 'text-stop' : ''}`}>
                            {item.value}
                        </span>
                        <span className="mt-1 text-xs text-muted">{item.note}</span>
                    </li>
                );
            })}
        </ul>
    );
}

/** Approvals per reviewer as bars on one scale. */
function ReviewLoad({ reviewers }: { reviewers: [string, number][] }) {
    if (reviewers.length === 0) {
        return (
            <p className="rounded-xl border border-dashed border-rule bg-white p-4 text-sm text-muted">
                No approvals yet.
            </p>
        );
    }
    const most = Math.max(1, ...reviewers.map(([, count]) => count));
    return (
        <ul className="space-y-2 rounded-xl border border-rule bg-white p-4 shadow-sm">
            {reviewers.map(([name, count]) => (
                <li key={name} className="grid grid-cols-[minmax(6rem,10rem)_1fr_2rem] items-center gap-3 text-sm">
                    <span className="truncate">{name}</span>
                    <div className="h-2.5 rounded-full bg-paper" role="img" aria-label={`${name}: ${count} approvals`}>
                        <div className="h-2.5 rounded-full bg-sign" style={{ width: `${(count * 100) / most}%` }} />
                    </div>
                    <span className="text-right tabular-nums">{count}</span>
                </li>
            ))}
        </ul>
    );
}

const share = (part: number, whole: number) => (whole === 0 ? '–' : `${Math.round((part * 100) / whole)}%`);

const bandNames = { low: 'Low risk', medium: 'Medium risk', high: 'High risk', unscored: 'Not scored' } as const;

const fates = [
    { key: 'kept', label: 'Kept', fill: 'bg-sign' },
    { key: 'reworked', label: 'Reworked', fill: 'bg-live' },
    { key: 'reverted', label: 'Reverted', fill: 'bg-stop' },
] as const;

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
                <div className="mb-3 flex gap-3 rounded-xl border border-amber/60 bg-amber/10 px-4 py-3 text-sm">
                    <Icon name="warning" className="mt-0.5 size-4" />
                    <div>
                        <p>{audits.signal}</p>
                        <p className="mt-1">
                            <Link href="/rule-sets" className="font-medium text-sign hover:underline">
                                Propose a rule change
                            </Link>
                            . Audits only report: the rules change only when someone proposes and approves a new
                            version.
                        </p>
                    </div>
                </div>
            )}
            <div className="grid gap-3 md:grid-cols-2">
                <div className="rounded-xl border border-rule bg-white p-4 shadow-sm">
                    <div className="mb-3 flex flex-wrap items-baseline justify-between gap-2">
                        <p className="text-sm font-medium">By risk band</p>
                        <Legend parts={[...fates]} />
                    </div>
                    <ul className="space-y-3">
                        {audits.bands.map((band) => (
                            <li key={band.band}>
                                <div className="flex items-baseline justify-between gap-4 text-sm">
                                    <span>{bandNames[band.band]}</span>
                                    <span className="text-xs text-muted">
                                        {band.audited === 0
                                            ? 'None audited'
                                            : `${band.audited} audited · ${share(band.reworked + band.reverted, band.audited)} not kept`}
                                    </span>
                                </div>
                                <PartsBar
                                    parts={fates.map((fate) => ({ ...fate, value: band[fate.key] }))}
                                    total={band.audited}
                                    label={bandNames[band.band]}
                                />
                            </li>
                        ))}
                    </ul>
                </div>
                <div className="rounded-xl border border-rule bg-white p-4 shadow-sm">
                    <p className="mb-3 text-sm font-medium">By risk factor: share not kept</p>
                    {audits.factors.length === 0 ? (
                        <p className="text-sm text-muted">No audited change had a score yet.</p>
                    ) : (
                        <ul className="space-y-3">
                            {audits.factors.map((factor) => (
                                <li key={factor.factor}>
                                    <div className="flex items-baseline justify-between gap-4 text-sm">
                                        <span className="font-mono text-xs">{factor.factor}</span>
                                        <span className="text-xs text-muted">
                                            {factor.not_kept} of {factor.audited} not kept (
                                            {share(factor.not_kept, factor.audited)})
                                        </span>
                                    </div>
                                    <div
                                        className="my-1 h-2.5 rounded-full bg-paper"
                                        role="img"
                                        aria-label={`${factor.factor}: ${factor.not_kept} of ${factor.audited} not kept`}
                                    >
                                        <div
                                            className="h-2.5 rounded-full bg-stop"
                                            style={{
                                                width: `${factor.audited === 0 ? 0 : (factor.not_kept * 100) / factor.audited}%`,
                                            }}
                                        />
                                    </div>
                                </li>
                            ))}
                        </ul>
                    )}
                </div>
            </div>
            <details className="mt-2 text-sm">
                <summary className="cursor-pointer text-muted hover:text-ink">Show the numbers as a table</summary>
                <div className="mt-2 grid gap-3 md:grid-cols-2">
                    <table className="w-full rounded-lg border border-rule bg-white text-sm">
                        <thead className="text-left text-xs text-muted">
                            <tr className="border-b border-rule">
                                <th className="px-3 py-2 font-normal">Band</th>
                                <th className="px-3 py-2 text-right font-normal">Audited</th>
                                <th className="px-3 py-2 text-right font-normal">Kept</th>
                                <th className="px-3 py-2 text-right font-normal">Reworked</th>
                                <th className="px-3 py-2 text-right font-normal">Reverted</th>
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
                            {audits.factors.map((factor) => (
                                <tr key={factor.factor} className="border-b border-rule last:border-0">
                                    <td className="px-3 py-2 font-mono text-xs">{factor.factor}</td>
                                    <td className="px-3 py-2 text-right">{factor.audited}</td>
                                    <td className="px-3 py-2 text-right">{factor.not_kept}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            </details>
            {audits.not_kept.length > 0 && (
                <ul className="mt-3 divide-y divide-rule rounded-xl border border-rule bg-white text-sm shadow-sm">
                    {audits.not_kept.map((change) => (
                        <li key={change.run_id} className="flex gap-3 px-4 py-3">
                            <span
                                className={`mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full ${
                                    change.fate === 'reverted' ? 'bg-stop text-white' : 'bg-live text-white'
                                }`}
                                aria-hidden="true"
                            >
                                <Icon name={change.fate === 'reverted' ? 'reverted' : 'assist'} className="size-3.5" />
                            </span>
                            <div className="min-w-0">
                                <Link href={`/runs/${change.run_id}`} className="font-medium text-sign hover:underline">
                                    {change.ticket}
                                </Link>{' '}
                                <span className="text-muted">
                                    {change.fate} · {bandNames[change.band as BandOutcome['band']] ?? change.band}
                                    {change.score !== null && `, score ${change.score}`}
                                </span>
                                <p className="truncate font-mono text-xs text-muted">{change.paths.join(', ')}</p>
                            </div>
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
        icon: 'check',
        color: '#091540',
        count: (kind: KindOutcome) => kind.stayed_away,
    },
    {
        key: 'back',
        label: 'Came back',
        icon: 'reverted',
        color: '#f2b705',
        count: (kind: KindOutcome) => kind.came_back,
    },
    {
        key: 'due',
        label: 'Merged, follow-up due',
        icon: null,
        color: '#1b2cc1',
        count: (kind: KindOutcome) => kind.merged - kind.came_back - kind.stayed_away,
    },
    {
        key: 'started',
        label: 'Started, not merged',
        icon: null,
        color: '#7692ff',
        count: (kind: KindOutcome) => kind.started - kind.merged,
    },
    {
        key: 'waiting',
        label: 'Waiting for a person',
        icon: null,
        color: '#abd2fa',
        count: (kind: KindOutcome) => kind.proposed - kind.started - kind.dismissed,
    },
    {
        key: 'dismissed',
        label: 'Dismissed',
        icon: null,
        color: '#7e848f',
        count: (kind: KindOutcome) => kind.dismissed,
    },
] as const;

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
            <div className="h-1.5 rounded-r-full bg-[#b9c0cc]" style={{ width: `${(before * 100) / longest}%` }} />
            <span className="tabular-nums">{minutes(before)}</span>
            <span className="text-muted">Since</span>
            <div className="h-1.5 rounded-r-full bg-sign" style={{ width: `${(after * 100) / longest}%` }} />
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
            <div className="mb-4 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                <StatTile
                    icon="proposals"
                    color="bg-sign"
                    label="Proposed"
                    value={total((kind) => kind.proposed)}
                    note="From production signals"
                />
                <StatTile
                    icon="progress"
                    color="bg-live"
                    label="In progress"
                    value={total((kind) => kind.proposed - kind.dismissed - kind.came_back - kind.stayed_away)}
                    note="Not started, started, or merged and due a follow-up"
                />
                <StatTile
                    icon="check"
                    color="bg-ink"
                    label="Stayed away"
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
                <StatTile
                    icon="reverted"
                    color="bg-amber"
                    label="Came back"
                    value={total((kind) => kind.came_back)}
                    note="Seen again after the merge"
                />
            </div>
            <div className="rounded-xl border border-rule bg-white shadow-sm">
                <div className="border-b border-rule px-4 py-3">
                    <Legend
                        parts={stages.map((stage) => ({
                            key: stage.key,
                            label: stage.label,
                            fill: stage.color,
                            icon: stage.icon,
                        }))}
                    />
                </div>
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
                                    className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full bg-amber text-ink"
                                    aria-hidden="true"
                                >
                                    <Icon name="reverted" className="size-3.5" />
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
            <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold">Metrics</h1>
                    <p className="mt-1 text-sm text-muted">Runs started in the last {days} days.</p>
                </div>
                <nav aria-label="Period" className="flex gap-1 rounded-lg border border-rule bg-white p-1 text-sm">
                    {[7, 30, 90].map((window) => (
                        <Link
                            key={window}
                            href={`/metrics?days=${window}`}
                            aria-current={window === days ? 'page' : undefined}
                            className={`rounded-md px-3 py-1.5 ${window === days ? 'bg-sign text-white' : 'text-muted hover:bg-paper hover:text-ink'}`}
                        >
                            {window} days
                        </Link>
                    ))}
                </nav>
            </div>

            {organizations.length === 0 && (
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    Metrics are shown to chief engineers, rule approvers and auditors.
                </p>
            )}

            {organizations.map(({ organization, metrics }) => (
                <div key={organization.id} className="mb-10">
                    <Section title={organization.name}>
                        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                            <StatTile
                                icon="runs"
                                color="bg-sign"
                                label="Runs"
                                value={metrics.runs}
                                note={`${metrics.delivered} delivered`}
                            />
                            <StatTile
                                icon="clock"
                                color="bg-live"
                                label="Time to delivery"
                                value={duration(metrics.time_to_delivery.median_seconds)}
                                note={`Median · 90th percentile ${duration(metrics.time_to_delivery.p90_seconds)}`}
                            />
                            <StatTile
                                icon="merged"
                                color="bg-sign"
                                label="Time to merge"
                                value={duration(metrics.time_to_merge.median_seconds)}
                                note={`Median · 90th percentile ${duration(metrics.time_to_merge.p90_seconds)} · ${metrics.merged} merged, ${metrics.closed_unmerged} closed unmerged`}
                            />
                            <StatTile
                                icon="waiting"
                                color="bg-amber"
                                label="Wait for review"
                                value={duration(metrics.review_wait.median_seconds)}
                                note={`Median · 90th percentile ${duration(metrics.review_wait.p90_seconds)}`}
                            />
                        </div>
                        <div className="mt-3 grid gap-3 lg:grid-cols-[3fr_1fr]">
                            <RunsByStatus byStatus={metrics.by_status} total={metrics.runs} />
                            <StatTile
                                icon="cost"
                                color="bg-good"
                                label="Cost per delivered change"
                                value={dollars(metrics.cost_per_delivered_change_cents)}
                                note={`${dollars(metrics.spent_cents)} spent in all`}
                            />
                        </div>
                    </Section>

                    <Section title="Guardrails">
                        <Guardrails metrics={metrics} />
                    </Section>

                    <Section
                        title="Review load"
                        aside={
                            metrics.awaiting_approval > 0 && (
                                <span className="flex items-center gap-1.5 rounded-full bg-amber/25 px-2.5 py-0.5 text-xs font-medium">
                                    <Icon name="waiting" className="size-3" />
                                    {metrics.awaiting_approval} waiting now
                                </span>
                            )
                        }
                    >
                        <ReviewLoad reviewers={metrics.approvals_by_reviewer} />
                    </Section>

                    <Audits audits={metrics.audits} days={days} />

                    <Proposals proposals={metrics.proposals} days={days} />

                    <Section title="Not measured here">
                        <ul className="space-y-1.5 rounded-xl border border-dashed border-rule bg-white px-4 py-3 text-sm text-muted">
                            {metrics.not_measured.map((line) => (
                                <li key={line} className="flex gap-2">
                                    <span className="mt-2 size-1.5 shrink-0 rounded-full bg-rule" aria-hidden="true" />
                                    {line}
                                </li>
                            ))}
                        </ul>
                    </Section>
                </div>
            ))}
        </Layout>
    );
}
