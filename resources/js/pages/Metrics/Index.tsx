import { Link } from '@inertiajs/react';
import { useState } from 'react';

import Layout, { Section } from '../../components/Layout';
import { Icon, type IconName } from '../../components/icons';
import { Logo, agentLogos } from '../../components/logos';
import { StatTile } from '../../components/overview';
import { groupOf, groups } from '../../components/progress';
import { kindLabels, minutes, signalName } from '../../components/proposals';
import { agentLabels } from '../../components/rules/summary';
import { tokens } from '../../components/tokens';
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

/** What became of a set of build runs. */
interface Outcomes {
    runs: number;
    delivered: number;
    sent_back: number;
    declined: number;
    stopped: number;
    going: number;
    first_attempts_decided: number;
    first_attempts_approved: number;
    kept: number;
    reworked: number;
    reverted: number;
    spent_cents: number;
    /** Runs their requester's own plan paid for, and the tokens they used of it. */
    own_plan: number;
    /** Those of them on people's own computers, whose tokens nobody counted. */
    unmeasured: number;
    plan_tokens: number;
    /** Null when a plan paid for any of the runs, since their cost isn't known. */
    cost_per_kept_change_cents: number | null;
    /** Null unless plans paid for every run. */
    tokens_per_kept_change: number | null;
    time_to_delivery: Spread;
}

/** One agent on one model route; each run counts once, whichever attempt it was. */
interface Scorecard extends Outcomes {
    agent: string;
    route: string | null;
}

/** A challenger beside the usual route, over the same projects and window. */
interface Comparison {
    agent: string | null;
    route: string | null;
    share: number;
    projects: string[];
    challenger: Outcomes;
    usual: Outcomes;
    /** Runs drawn for the challenger that some level didn't allow it. */
    refused: number;
}

interface Scorecards {
    overall: Scorecard[];
    projects: { project_id: number; name: string; scorecards: Scorecard[] }[];
    challengers: Comparison[];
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
    /** Tokens used of people's own plans. */
    plan_tokens: number;
    cost_per_delivered_change_cents: number | null;
    audits: Calibration;
    proposals: ProposalOutcomes;
    scorecards: Scorecards;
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

/** What a kept change cost: money, or tokens where people's own plans paid for every run. */
const perKept = (side: Outcomes) =>
    side.tokens_per_kept_change === null
        ? dollars(side.cost_per_kept_change_cents)
        : `${tokens(side.tokens_per_kept_change)} tokens`;

/** What the runs used, in money, in tokens of people's own plans, or both. */
const spent = (side: Outcomes) => {
    if (side.unmeasured > 0 && side.unmeasured === side.runs) return 'Not measured';
    const parts = [
        (side.own_plan < side.runs || side.spent_cents > 0 || side.own_plan === 0) && dollars(side.spent_cents),
        side.own_plan > side.unmeasured && `${tokens(side.plan_tokens)} tokens`,
        side.unmeasured > 0 && 'unmeasured',
    ];
    return parts.filter(Boolean).join(' + ');
};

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

/** What became of a scorecard's runs, done first. */
const outcomes = [
    { key: 'delivered', label: 'Delivered', fill: 'bg-sign' },
    { key: 'sent_back', label: 'Sent back', fill: 'bg-amber' },
    { key: 'declined', label: 'Declined', fill: '#7e848f' },
    { key: 'stopped', label: 'Stopped', fill: 'bg-stop' },
    { key: 'going', label: 'Still going', fill: 'bg-live' },
] as const;

/** Fewer runs than this are too few to compare with another scorecard. */
const COMPARABLE = 10;

const routeName = (card: Scorecard) => card.route ?? 'No model route';

function AgentMark({ agent }: { agent: string }) {
    const label = agentLabels[agent] ?? agent;
    if (agentLogos[agent]) {
        return <Logo service={agentLogos[agent]} name={label} />;
    }
    return (
        <span
            className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-rule bg-white text-sign"
            title={label}
        >
            <Icon name={agent === 'acp' ? 'protocol' : 'terminal'} className="size-5" />
        </span>
    );
}

/** A share of a whole as one bar on a track. */
function Meter({ value, total, label }: { value: number; total: number; label: string }) {
    return (
        <div className="my-1 h-2.5 rounded-full bg-paper" role="img" aria-label={`${label}: ${value} of ${total}`}>
            {total > 0 && value > 0 && (
                <div className="h-2.5 rounded-full bg-sign" style={{ width: `${(value * 100) / total}%` }} />
            )}
        </div>
    );
}

function ScorecardCard({ card, afterDays }: { card: Scorecard; afterDays: number }) {
    const ended = card.runs - card.going;
    const audited = card.kept + card.reworked + card.reverted;
    const label = agentLabels[card.agent] ?? card.agent;
    return (
        <li className="flex flex-col gap-4 rounded-xl border border-rule bg-white p-4 shadow-sm">
            <div className="flex items-center gap-3">
                <AgentMark agent={card.agent} />
                <div className="min-w-0 flex-1">
                    <p className="truncate font-medium">{label}</p>
                    <p className={`truncate text-xs text-muted ${card.route ? 'font-mono' : ''}`}>{routeName(card)}</p>
                </div>
                <div className="shrink-0 text-right">
                    <p className="text-xl leading-none font-semibold tabular-nums">{card.runs}</p>
                    <p className="mt-1 text-xs text-muted">{card.runs === 1 ? 'run' : 'runs'}</p>
                </div>
            </div>
            {card.runs < COMPARABLE && (
                <p className="-mt-2 flex items-center gap-1.5 text-xs text-muted">
                    <Icon name="warning" className="size-3" />
                    Fewer than {COMPARABLE} runs: too few to compare
                </p>
            )}

            <div>
                <div className="flex flex-wrap items-baseline justify-between gap-x-4 text-sm">
                    <span>What became of the runs</span>
                    <span className="text-xs text-muted">
                        {ended === 0
                            ? 'None ended yet'
                            : `${card.delivered} of ${ended} ended delivered (${share(card.delivered, ended)})`}
                    </span>
                </div>
                <PartsBar
                    parts={outcomes.map((outcome) => ({ ...outcome, value: card[outcome.key] }))}
                    total={card.runs}
                    label={`Runs of ${label} on ${routeName(card)}`}
                />
            </div>

            <div>
                <div className="flex flex-wrap items-baseline justify-between gap-x-4 text-sm">
                    <span>Approved on the first attempt</span>
                    <span className="text-xs text-muted">
                        {card.first_attempts_decided === 0
                            ? 'No first attempt decided yet'
                            : `${card.first_attempts_approved} of ${card.first_attempts_decided} decided (${share(
                                  card.first_attempts_approved,
                                  card.first_attempts_decided,
                              )})`}
                    </span>
                </div>
                <Meter
                    value={card.first_attempts_approved}
                    total={card.first_attempts_decided}
                    label="First attempts approved"
                />
            </div>

            <div>
                <div className="flex flex-wrap items-baseline justify-between gap-x-4 text-sm">
                    <span>After audit</span>
                    <span className="text-xs text-muted">
                        {card.delivered === 0
                            ? 'Nothing delivered'
                            : audited === 0
                              ? `None audited yet, ${afterDays} days after merging`
                              : `${audited} of ${card.delivered} delivered audited`}
                    </span>
                </div>
                <PartsBar
                    parts={fates.map((fate) => ({ ...fate, value: card[fate.key] }))}
                    total={audited}
                    label="Audited changes"
                />
            </div>

            <dl className="mt-auto grid grid-cols-3 grid-rows-[auto_auto_auto] gap-x-3 border-t border-rule pt-3 text-xs">
                <div className="row-span-3 grid grid-rows-subgrid">
                    <dt className="text-muted">Per kept change</dt>
                    <dd className="mt-0.5 text-base font-semibold tabular-nums">{perKept(card)}</dd>
                </div>
                <div className="row-span-3 grid grid-rows-subgrid">
                    <dt className="text-muted">To delivery</dt>
                    <dd className="mt-0.5 text-base font-semibold tabular-nums">
                        {duration(card.time_to_delivery.median_seconds)}
                    </dd>
                    {card.time_to_delivery.count > 1 && (
                        <dd className="text-muted">90th {duration(card.time_to_delivery.p90_seconds)}</dd>
                    )}
                </div>
                <div className="row-span-3 grid grid-rows-subgrid">
                    <dt className="text-muted">Spent</dt>
                    <dd className="mt-0.5 text-base font-semibold tabular-nums">{spent(card)}</dd>
                    {card.own_plan > 0 && <dd className="text-muted">On people&apos;s own plans</dd>}
                </div>
            </dl>
        </li>
    );
}

/** The challenger's name: its agent, its route, or both. */
function challengerName(comparison: Comparison) {
    const agent = comparison.agent ? (agentLabels[comparison.agent] ?? comparison.agent) : null;
    if (agent && comparison.route) return `${agent} on ${comparison.route}`;
    return agent ?? `The ${comparison.route} route`;
}

interface Measure {
    label: string;
    /** The side's value as text, and a number to size its bar by. */
    of: (side: Outcomes) => { text: string; value: number | null; note?: string };
    /** What the value counts, where two sides may count different things and can't be compared. */
    unit?: (side: Outcomes) => string;
    /** Whether a smaller value is better, so the bar shows the smaller one as the larger. */
    lower?: boolean;
}

const rate = (part: number, whole: number) => (whole === 0 ? null : (part * 100) / whole);

const measures: Measure[] = [
    {
        label: 'Delivered',
        of: (side) => {
            const ended = side.runs - side.going;
            return {
                text: share(side.delivered, ended),
                value: rate(side.delivered, ended),
                note: `of ${ended} ended`,
            };
        },
    },
    {
        label: 'Approved on the first attempt',
        of: (side) => ({
            text: share(side.first_attempts_approved, side.first_attempts_decided),
            value: rate(side.first_attempts_approved, side.first_attempts_decided),
            note: `of ${side.first_attempts_decided} decided`,
        }),
    },
    {
        label: 'Kept after audit',
        of: (side) => {
            const audited = side.kept + side.reworked + side.reverted;
            return { text: share(side.kept, audited), value: rate(side.kept, audited), note: `of ${audited} audited` };
        },
    },
    {
        label: 'Cost per kept change',
        of: (side) => ({ text: perKept(side), value: side.tokens_per_kept_change ?? side.cost_per_kept_change_cents }),
        unit: (side) => (side.tokens_per_kept_change === null ? 'cents' : 'tokens'),
        lower: true,
    },
    {
        label: 'Median time to delivery',
        of: (side) => ({
            text: duration(side.time_to_delivery.median_seconds),
            value: side.time_to_delivery.median_seconds,
        }),
        lower: true,
    },
];

/** Two bars, the challenger's above the usual route's, sized against each other. */
function Versus({ measure, comparison }: { measure: Measure; comparison: Comparison }) {
    const sides = [
        { key: 'challenger', label: 'Challenger', fill: 'bg-live', ...measure.of(comparison.challenger) },
        { key: 'usual', label: 'Usual route', fill: 'bg-sign', ...measure.of(comparison.usual) },
    ];
    const known = sides.map((side) => side.value).filter((value): value is number => value !== null);
    const least = Math.min(...known);
    // Rates are percents already. Where smaller is better, the better side gets the full bar.
    const alike = !measure.unit || measure.unit(comparison.challenger) === measure.unit(comparison.usual);
    const width = (value: number | null) => {
        if (value === null || !alike) return 0;
        if (!measure.lower) return value;
        return value === 0 ? 100 : (least * 100) / value;
    };
    return (
        <div>
            <p className="text-sm">{measure.label}</p>
            <div className="mt-1 space-y-1">
                {sides.map((side) => (
                    <div key={side.key} className="grid grid-cols-[6.5rem_1fr_auto] items-center gap-2 text-xs">
                        <span className="text-muted">{side.label}</span>
                        <div
                            className="h-2.5 rounded-full bg-paper"
                            role="img"
                            aria-label={`${side.label}: ${side.text}${side.note ? ` ${side.note}` : ''}`}
                        >
                            {width(side.value) > 0 && (
                                <div
                                    className={`h-2.5 rounded-full ${side.fill}`}
                                    style={{ width: `${Math.max(width(side.value), 2)}%` }}
                                />
                            )}
                        </div>
                        <span className="w-24 text-right tabular-nums">
                            <span className="font-semibold">{side.text}</span>
                            {side.note && <span className="ml-1 text-muted">{side.note}</span>}
                        </span>
                    </div>
                ))}
            </div>
        </div>
    );
}

function Challengers({ comparisons, days }: { comparisons: Comparison[]; days: number }) {
    return (
        <Section title="Challengers">
            <p className="mb-3 text-sm text-muted">
                Each challenger the rules name, beside the usual route, from the build runs started in the last {days}{' '}
                days in the projects whose rules name it. Which changes go is a draw no one picks. This only reports:
                making a challenger the usual route is a rule change a second admin approves.
            </p>
            <ul className="grid gap-3 lg:grid-cols-2">
                {comparisons.map((comparison) => {
                    const total = comparison.challenger.runs + comparison.usual.runs;
                    const few = Math.min(comparison.challenger.runs, comparison.usual.runs) < COMPARABLE;
                    return (
                        <li
                            key={`${comparison.agent ?? ''} ${comparison.route ?? ''}`}
                            className="flex min-w-0 flex-col gap-4 rounded-xl border border-rule bg-white p-4 shadow-sm"
                        >
                            <div className="flex items-start gap-3">
                                {comparison.agent ? (
                                    <AgentMark agent={comparison.agent} />
                                ) : (
                                    <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-rule bg-white text-sign">
                                        <Icon name="models" className="size-5" />
                                    </span>
                                )}
                                <div className="min-w-0 flex-1">
                                    <p className="font-medium break-words">{challengerName(comparison)}</p>
                                    <p className="text-xs break-words text-muted">
                                        {comparison.projects.join(', ') || 'No project'}
                                    </p>
                                </div>
                                <span className="shrink-0 rounded-full bg-live/20 px-2.5 py-0.5 text-xs font-medium">
                                    {comparison.share}% of build runs
                                </span>
                            </div>

                            <div>
                                <div className="flex items-baseline justify-between text-sm">
                                    <span>Runs on each side</span>
                                    <span className="text-xs text-muted tabular-nums">
                                        {comparison.challenger.runs} challenger · {comparison.usual.runs} usual
                                    </span>
                                </div>
                                <div
                                    className="mt-1 flex h-3 gap-0.5 overflow-hidden rounded-full bg-paper"
                                    role="img"
                                    aria-label={`${comparison.challenger.runs} of ${total} runs went to the challenger`}
                                >
                                    {comparison.challenger.runs > 0 && (
                                        <div
                                            className="h-full bg-live"
                                            style={{ width: `${(comparison.challenger.runs * 100) / total}%` }}
                                        />
                                    )}
                                    {comparison.usual.runs > 0 && <div className="h-full flex-1 bg-sign" />}
                                </div>
                                {few && (
                                    <p className="mt-1.5 flex items-center gap-1.5 text-xs text-muted">
                                        <Icon name="warning" className="size-3" />
                                        Fewer than {COMPARABLE} runs on a side: too few to compare
                                    </p>
                                )}
                                {comparison.refused > 0 && (
                                    <p className="mt-1.5 flex items-center gap-1.5 text-xs text-muted">
                                        <Icon name="blocked" className="size-3" />
                                        {comparison.refused} {comparison.refused === 1 ? 'run' : 'runs'} drawn for the
                                        challenger took the usual route, since some level didn’t allow it. Each run’s
                                        journal says why.
                                    </p>
                                )}
                            </div>

                            {measures.map((measure) => (
                                <Versus key={measure.label} measure={measure} comparison={comparison} />
                            ))}
                        </li>
                    );
                })}
            </ul>
        </Section>
    );
}

function AgentScorecards({ scorecards, days, afterDays }: { scorecards: Scorecards; days: number; afterDays: number }) {
    const [projectId, setProjectId] = useState<number | null>(null);
    const project = scorecards.projects.find((candidate) => candidate.project_id === projectId);
    const cards = project ? project.scorecards : scorecards.overall;
    const choices = [
        { id: null, name: 'All projects' },
        ...scorecards.projects.map((p) => ({ id: p.project_id, name: p.name })),
    ];
    return (
        <Section title="Agent scorecards">
            <p className="mb-3 text-sm text-muted">
                Each agent on each model route, from the build runs started in the last {days} days. A run counts once,
                under the agent and route it ran with, sent-back attempts included. Cost per kept change is everything
                the agent spent over the changes audits found kept. Scorecards only report: they change no route and no
                rule.
            </p>
            {scorecards.overall.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-4 text-sm text-muted">
                    No build runs in the last {days} days.
                </p>
            ) : (
                <>
                    {scorecards.projects.length > 1 && (
                        <div
                            role="group"
                            aria-label="Project"
                            className="mb-3 flex gap-1 overflow-x-auto rounded-lg border border-rule bg-white p-1 text-sm sm:inline-flex sm:max-w-full"
                        >
                            {choices.map((choice) => (
                                <button
                                    key={choice.id ?? 'all'}
                                    type="button"
                                    aria-pressed={choice.id === (project?.project_id ?? null)}
                                    onClick={() => setProjectId(choice.id)}
                                    className={`shrink-0 rounded-md px-3 py-1.5 whitespace-nowrap ${
                                        choice.id === (project?.project_id ?? null)
                                            ? 'bg-sign text-white'
                                            : 'text-muted hover:bg-paper hover:text-ink'
                                    }`}
                                >
                                    {choice.name}
                                </button>
                            ))}
                        </div>
                    )}
                    <div className="mb-3 flex flex-wrap gap-x-8 gap-y-2 rounded-xl border border-rule bg-white px-4 py-3">
                        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
                            <span className="text-xs font-medium">Runs</span>
                            <Legend parts={[...outcomes]} />
                        </div>
                        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
                            <span className="text-xs font-medium">After audit</span>
                            <Legend parts={[...fates]} />
                        </div>
                    </div>
                    <ul className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
                        {cards.map((card) => (
                            <ScorecardCard
                                key={`${card.agent} ${card.route ?? ''}`}
                                card={card}
                                afterDays={afterDays}
                            />
                        ))}
                    </ul>
                    <details className="mt-2 text-sm">
                        <summary className="cursor-pointer text-muted hover:text-ink">
                            Show the numbers as a table
                        </summary>
                        <div className="mt-2 overflow-x-auto rounded-lg border border-rule bg-white">
                            <table className="w-full text-sm">
                                <thead className="text-left text-xs whitespace-nowrap text-muted">
                                    <tr className="border-b border-rule">
                                        <th className="px-3 py-2 font-normal">Agent</th>
                                        <th className="px-3 py-2 font-normal">Route</th>
                                        <th className="px-3 py-2 text-right font-normal">Runs</th>
                                        {outcomes.map((outcome) => (
                                            <th key={outcome.key} className="px-3 py-2 text-right font-normal">
                                                {outcome.label}
                                            </th>
                                        ))}
                                        <th className="px-3 py-2 text-right font-normal">First attempts approved</th>
                                        {fates.map((fate) => (
                                            <th key={fate.key} className="px-3 py-2 text-right font-normal">
                                                {fate.label}
                                            </th>
                                        ))}
                                        <th className="px-3 py-2 text-right font-normal">Per kept change</th>
                                        <th className="px-3 py-2 text-right font-normal">To delivery</th>
                                        <th className="px-3 py-2 text-right font-normal">Spent</th>
                                    </tr>
                                </thead>
                                <tbody className="tabular-nums">
                                    {cards.map((card) => (
                                        <tr
                                            key={`${card.agent} ${card.route ?? ''}`}
                                            className="border-b border-rule last:border-0"
                                        >
                                            <td className="px-3 py-2 whitespace-nowrap">
                                                {agentLabels[card.agent] ?? card.agent}
                                            </td>
                                            <td className="px-3 py-2 font-mono text-xs whitespace-nowrap">
                                                {routeName(card)}
                                            </td>
                                            <td className="px-3 py-2 text-right">{card.runs}</td>
                                            {outcomes.map((outcome) => (
                                                <td key={outcome.key} className="px-3 py-2 text-right">
                                                    {card[outcome.key]}
                                                </td>
                                            ))}
                                            <td className="px-3 py-2 text-right whitespace-nowrap">
                                                {card.first_attempts_approved} of {card.first_attempts_decided}
                                            </td>
                                            {fates.map((fate) => (
                                                <td key={fate.key} className="px-3 py-2 text-right">
                                                    {card[fate.key]}
                                                </td>
                                            ))}
                                            <td className="px-3 py-2 text-right">{perKept(card)}</td>
                                            <td className="px-3 py-2 text-right">
                                                {duration(card.time_to_delivery.median_seconds)}
                                            </td>
                                            <td className="px-3 py-2 text-right whitespace-nowrap">{spent(card)}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    </details>
                </>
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
                                note={
                                    metrics.plan_tokens > 0
                                        ? `${dollars(metrics.spent_cents)} spent in all, and ${tokens(metrics.plan_tokens)} tokens of people's own plans, which aren't in this figure`
                                        : `${dollars(metrics.spent_cents)} spent in all`
                                }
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

                    <AgentScorecards
                        scorecards={metrics.scorecards}
                        days={days}
                        afterDays={metrics.audits.after_days}
                    />

                    {metrics.scorecards.challengers.length > 0 && (
                        <Challengers comparisons={metrics.scorecards.challengers} days={days} />
                    )}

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
