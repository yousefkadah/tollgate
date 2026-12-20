import { Form, Link, usePoll } from '@inertiajs/react';
import { type ReactNode, useEffect } from 'react';

import Layout, { Badge, Hash, Section } from '../../components/Layout';
import { Stepper, groupOf, stepDetail, whereItIs } from '../../components/progress';
import { kindPaths } from '../../components/proposals';
import type {
    AgentRun,
    Audit,
    GatewayRequest,
    Project,
    Requirement,
    Review,
    Risk,
    RunEvent,
    RunStep,
    Severity,
    Verdict,
} from '../../types';
import { Icon } from '../../components/icons';
import { Logo, agentLogos } from '../../components/logos';
import { HiddenText } from './Create';

interface RuleRef {
    id: number;
    number: number;
    set: string;
    level: string;
    fingerprint: string;
}

interface ApprovalRow {
    id: number;
    candidate_hash: string;
    created_at: string | null;
    approver: { id: number; name: string } | null;
}

interface Props {
    run: AgentRun;
    project: Project;
    requester: { id: number; name: string };
    events: RunEvent[];
    approvals: ApprovalRow[];
    rules: RuleRef[];
    patch: string | null;
    code: string | null;
    canApprove: boolean;
    canDecline: boolean;
    /** Who declined the change and why, once someone has. */
    declined: { by: string | null; reason: string; at: string | null } | null;
    approvedByYou: boolean;
    stillNeeded: Requirement[];
    gateway: GatewayRequest[];
    steps: RunStep[];
}

/** How often the page refreshes while the run is in progress. */
const REFRESH_MS = 3000;

export default function Show({
    run,
    project,
    requester,
    events,
    approvals,
    rules,
    patch,
    code,
    canApprove,
    canDecline,
    declined,
    approvedByYou,
    stillNeeded,
    gateway,
    steps,
}: Props) {
    const live = groupOf[run.status] === 'in_progress';
    const { start, stop } = usePoll(REFRESH_MS, {}, { autoStart: false });
    useEffect(() => {
        if (live) start();
        else stop();
        return stop;
    }, [live, start, stop]);

    return (
        <Layout title={`Run #${run.id}`}>
            <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
                <div>
                    <p className="text-sm text-muted">
                        <Link href="/runs" className="hover:underline">
                            Runs
                        </Link>{' '}
                        / #{run.id}
                    </p>
                    <h1 className="mt-1 text-2xl font-semibold">{run.ticket_source?.title ?? run.ticket}</h1>
                    {run.ticket_source && (
                        <p className="mt-1 text-sm text-muted">
                            From{' '}
                            <a
                                href={run.ticket_source.url}
                                className="text-sign hover:underline"
                                target="_blank"
                                rel="noreferrer"
                            >
                                {run.ticket_source.reference}
                            </a>
                            {run.ticket_source.author && <> · opened by {run.ticket_source.author}</>}
                            {run.improvement && (
                                <>
                                    {' '}
                                    · proposed by Tollgate, so it may change only the paths the rules give{' '}
                                    {kindPaths[run.improvement]}
                                </>
                            )}
                        </p>
                    )}
                </div>
                <Badge value={run.status} />
            </div>

            <section
                aria-label="Progress"
                className={`mb-6 rounded-xl border bg-white p-5 shadow-sm ${
                    steps.some((step) => step.state === 'failed') ? 'border-stop/40' : 'border-rule'
                }`}
            >
                <div className="mb-4 flex items-center justify-between gap-4">
                    <p className="text-sm font-medium">{whereItIs(run, steps)}</p>
                    {live && (
                        <span className="flex items-center gap-1.5 text-xs text-muted">
                            <span className="relative flex size-2">
                                <span className="absolute inline-flex size-full animate-ping rounded-full bg-sign opacity-60" />
                                <span className="relative inline-flex size-2 rounded-full bg-sign" />
                            </span>
                            Updating live
                        </span>
                    )}
                </div>
                <Stepper
                    items={steps.map((step) => ({
                        label:
                            step.state === 'failed' && step.key === 'merged'
                                ? 'Closed'
                                : step.state === 'failed' && run.status === 'declined'
                                  ? 'Declined'
                                  : step.label,
                        detail: stepDetail(run, step),
                        state: step.state,
                    }))}
                />
            </section>

            {declined ? (
                <div className="mb-6 flex items-start gap-3 rounded-xl border border-stop/40 bg-stop/10 px-4 py-3 text-sm">
                    <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-stop text-white">
                        <Icon name="blocked" className="size-4" />
                    </span>
                    <div>
                        <p className="font-medium text-stop">
                            Declined{declined.by && <> by {declined.by}</>}
                            {declined.at && <> · {new Date(declined.at).toLocaleString()}</>}
                        </p>
                        <p className="mt-0.5 whitespace-pre-wrap text-ink">{declined.reason}</p>
                        <p className="mt-1 text-xs text-muted">The run has ended. Nothing was delivered.</p>
                    </div>
                </div>
            ) : (
                run.failure && (
                    <p className="mb-6 rounded border border-stop/40 bg-stop/10 px-4 py-3 text-sm text-stop">
                        {run.failure}
                    </p>
                )
            )}

            {run.delivery && (
                <p className="mb-6 rounded border border-sign/40 bg-sign/10 px-4 py-3 text-sm">
                    Delivered as a draft for review:{' '}
                    <a
                        href={run.delivery.url}
                        className="font-medium text-sign hover:underline"
                        target="_blank"
                        rel="noreferrer"
                    >
                        {run.delivery.url}
                    </a>{' '}
                    (branch <code className="font-mono">{run.delivery.branch}</code>, commit{' '}
                    <Hash value={run.delivery.commit} length={10} />)
                    {run.outcome?.state === 'closed' && (
                        <> Closed without merging {new Date(run.outcome.at).toLocaleString()}.</>
                    )}
                    {run.outcome?.state === 'merged' && run.outcome.head === run.delivery.commit && (
                        <> Merged as delivered {new Date(run.outcome.at).toLocaleString()}.</>
                    )}
                </p>
            )}

            {run.delivery && run.outcome?.state === 'merged' && run.outcome.head !== run.delivery.commit && (
                <p className="mb-6 rounded border border-stop/40 bg-stop/10 px-4 py-3 text-sm text-stop">
                    Merged {new Date(run.outcome.at).toLocaleString()} with commits no one approved in Tollgate: the
                    request's head was{' '}
                    {run.outcome.head ? <Hash value={run.outcome.head} length={10} /> : 'not reported'}, not the
                    delivered commit.
                </p>
            )}

            {run.audit && <AuditNote audit={run.audit} />}

            {run.ticket_source && run.ticket_source.hidden.length > 0 && (
                <HiddenText items={run.ticket_source.hidden} />
            )}

            {run.status === 'awaiting_approval' && code && (
                <ApprovalPanel
                    runId={run.id}
                    code={code}
                    canApprove={canApprove}
                    canDecline={canDecline}
                    approvedByYou={approvedByYou}
                    stillNeeded={stillNeeded}
                />
            )}

            <dl className="mb-8 grid grid-cols-2 gap-x-8 gap-y-3 rounded-lg border border-rule bg-white p-5 text-sm md:grid-cols-4">
                <Fact label="Project">{project.name}</Fact>
                <Fact label="Mode">{run.mode}</Fact>
                <Fact label="Agent">
                    {agentLogos[run.agent] && (
                        <Logo service={agentLogos[run.agent]} name={run.agent} bare size="mr-1.5 size-4 align-[-3px]" />
                    )}
                    {run.agent}
                </Fact>
                <Fact label="Requested by">{requester.name}</Fact>
                <Fact label="Base">
                    {run.base_ref} <Hash value={run.base_commit} length={10} />
                </Fact>
                <Fact label="Sealed tree">
                    <Hash value={run.seal_hash} />
                </Fact>
                <Fact label="Patch">
                    <Hash value={run.patch_hash} />
                </Fact>
                <Fact label="Cost">
                    ${(run.budget_spent_cents / 100).toFixed(2)} of ${(run.budget_reserved_cents / 100).toFixed(2)}{' '}
                    reserved
                </Fact>
            </dl>

            <Section title="Rules in force">
                <ul className="rounded-lg border border-rule bg-white text-sm">
                    {rules.map((rule) => (
                        <li
                            key={rule.id}
                            className="flex items-center justify-between border-b border-rule px-4 py-2 last:border-0"
                        >
                            <Link href={`/rule-versions/${rule.id}`} className="text-sign hover:underline">
                                {rule.set} v{rule.number}
                            </Link>
                            <span className="text-muted">
                                {rule.level} · <Hash value={rule.fingerprint} />
                            </span>
                        </li>
                    ))}
                    {rules.length === 0 && <li className="px-4 py-2 text-muted">No rule versions were in force.</li>}
                </ul>
            </Section>

            {run.violations && run.violations.length > 0 && (
                <Section title="Scope violations">
                    <ul className="rounded-lg border border-stop/40 bg-white text-sm text-stop">
                        {run.violations.map((violation) => (
                            <li key={violation} className="border-b border-rule px-4 py-2 last:border-0">
                                {violation}
                            </li>
                        ))}
                    </ul>
                </Section>
            )}

            {run.report && (
                <Section
                    title="Independent verification"
                    aside={
                        <span className="text-xs text-muted">
                            {run.report.isolated ? 'isolated' : 'NOT isolated'} {run.report.sandbox} ·{' '}
                            {run.report.image.split('@')[0]}
                        </span>
                    }
                >
                    <table className="w-full rounded-lg border border-rule bg-white text-sm">
                        <tbody>
                            {run.report.checks.map((check) => (
                                <tr key={check.name} className="border-b border-rule last:border-0">
                                    <td className="px-4 py-2 font-medium">{check.name}</td>
                                    <td className="px-4 py-2 font-mono text-xs">{check.command.join(' ')}</td>
                                    <td className="px-4 py-2 text-muted">{check.exit}</td>
                                    <td className="px-4 py-2 text-muted">{(check.duration_ms / 1000).toFixed(1)}s</td>
                                    <td className="px-4 py-2 text-right">
                                        <Badge value={check.passed ? 'passed' : 'failed'} />
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </Section>
            )}

            {patch !== null && (
                <Section title={`Diff · ${run.changes?.length ?? 0} ${run.changes?.length === 1 ? 'file' : 'files'}`}>
                    <Diff patch={patch} />
                </Section>
            )}

            {run.routing && <ModelSection run={run} gateway={gateway} />}

            {run.review?.risk && <RiskSection risk={run.review.risk} />}

            {run.review && <ReviewSection review={run.review} />}

            {run.ticket_source && run.ticket_source.acceptance_criteria.length > 0 && (
                <Section title="Acceptance criteria from the ticket">
                    <ul className="list-disc rounded-lg border border-rule bg-white py-3 pr-4 pl-8 text-sm">
                        {run.ticket_source.acceptance_criteria.map((item, index) => (
                            <li key={index}>{item}</li>
                        ))}
                    </ul>
                </Section>
            )}

            {run.findings && (
                <Section title="Findings">
                    <pre className="overflow-x-auto rounded-lg border border-rule bg-white p-4 font-mono text-xs whitespace-pre-wrap">
                        {run.findings}
                    </pre>
                </Section>
            )}

            {run.evidence && (
                <Section title="Evidence">
                    <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-rule bg-white p-4 text-sm">
                        <p>
                            {run.evidence.signatures.length > 0 ? (
                                <>
                                    An in-toto statement of this change, signed by key{' '}
                                    <Hash value={run.evidence.signatures[0].keyid} length={16} />. Check it with{' '}
                                    <code className="font-mono text-xs">laravel tollgate:verify-evidence {run.id}</code>
                                    .
                                </>
                            ) : (
                                <span className="text-stop">
                                    An in-toto statement of this change, unsigned: no evidence key was configured when
                                    it was delivered.
                                </span>
                            )}
                        </p>
                        <a
                            href={`/runs/${run.id}/evidence`}
                            className="rounded border border-rule px-3 py-1.5 hover:bg-paper"
                        >
                            Download
                        </a>
                    </div>
                </Section>
            )}

            {approvals.length > 0 && (
                <Section title="Approvals">
                    <ul className="rounded-lg border border-rule bg-white text-sm">
                        {approvals.map((approval) => (
                            <li key={approval.id} className="flex justify-between px-4 py-2">
                                <span>{approval.approver?.name ?? 'Unknown'}</span>
                                <Hash value={approval.candidate_hash} />
                            </li>
                        ))}
                    </ul>
                </Section>
            )}

            <Section title="Journal">
                <ol className="rounded-lg border border-rule bg-white font-mono text-xs">
                    {events.map((event) => (
                        <li
                            key={event.id}
                            className="grid grid-cols-[3rem_12rem_1fr_auto] gap-3 border-b border-rule px-4 py-1.5 last:border-0"
                        >
                            <span className="text-muted">{event.seq}</span>
                            <span>{event.kind}</span>
                            <span className="truncate text-muted">{event.payload}</span>
                            <Hash value={event.hash} length={8} />
                        </li>
                    ))}
                </ol>
            </Section>
        </Layout>
    );
}

function ApprovalPanel({
    runId,
    code,
    canApprove,
    canDecline,
    approvedByYou,
    stillNeeded,
}: {
    runId: number;
    code: string;
    canApprove: boolean;
    canDecline: boolean;
    approvedByYou: boolean;
    stillNeeded: Requirement[];
}) {
    const [last] = stillNeeded;
    const delivers = stillNeeded.length === 1 && !last.role && last.approvals - (last.have ?? 0) === 1;
    return (
        <section aria-labelledby="approve" className="mb-8 rounded-lg border-2 border-amber bg-white p-5">
            <h2 id="approve" className="text-lg font-semibold">
                Approve this exact change
            </h2>
            <p className="mt-1 text-sm text-muted">
                Read the diff and the verification below. Approval binds to this candidate only: any later change to the
                patch, the report or the rules voids it.
            </p>
            {stillNeeded.length > 0 && (
                <div className="mt-3 text-sm">
                    <p className="font-medium">Still needed before delivery:</p>
                    <ul className="mt-1 list-disc space-y-0.5 pl-5">
                        {stillNeeded.map((requirement, index) => (
                            <li key={index}>
                                <NeededApprovals requirement={requirement} />
                            </li>
                        ))}
                    </ul>
                </div>
            )}
            {canApprove ? (
                <Form action={`/runs/${runId}/approval`} method="post" className="mt-4 flex flex-wrap items-end gap-3">
                    {({ errors, processing }) => (
                        <>
                            <div>
                                <label htmlFor="code" className="mb-1 block text-sm">
                                    Type the confirmation code{' '}
                                    <code className="rounded bg-paper px-1.5 py-0.5 font-mono font-semibold">
                                        {code}
                                    </code>
                                </label>
                                <input
                                    id="code"
                                    name="code"
                                    autoComplete="off"
                                    spellCheck={false}
                                    required
                                    className="w-48 rounded border border-rule px-3 py-2 font-mono"
                                />
                                {errors.code && <p className="mt-1 text-sm text-stop">{errors.code}</p>}
                            </div>
                            <button
                                type="submit"
                                disabled={processing}
                                className="rounded bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                            >
                                {delivers ? 'Approve and deliver' : 'Approve'}
                            </button>
                        </>
                    )}
                </Form>
            ) : (
                <p className="mt-3 text-sm">
                    {approvedByYou
                        ? 'You approved this change. It waits for the approvals above.'
                        : 'You cannot approve this change.'}
                </p>
            )}
            {canDecline && <DeclineForm runId={runId} />}
        </section>
    );
}

/** Declining, folded away under the approval form so it is a deliberate second step. */
function DeclineForm({ runId }: { runId: number }) {
    return (
        <details className="group mt-5 border-t border-rule pt-4">
            <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 text-sm text-stop hover:underline">
                <Icon name="blocked" className="size-4" />
                Decline this change
            </summary>
            <Form action={`/runs/${runId}/decline`} method="post" className="mt-3 max-w-xl">
                {({ errors, processing }) => (
                    <>
                        <label htmlFor="reason" className="mb-1 block text-sm font-medium">
                            Why are you declining it?
                        </label>
                        <p className="mb-2 text-xs text-muted">
                            The run ends and nothing is delivered. The reason is kept in the run&apos;s journal.
                        </p>
                        <textarea
                            id="reason"
                            name="reason"
                            rows={3}
                            maxLength={2000}
                            required
                            className="w-full rounded-lg border border-rule p-3 text-sm"
                        />
                        {errors.reason && <p className="mt-1 text-sm text-stop">{errors.reason}</p>}
                        <button
                            type="submit"
                            disabled={processing}
                            className="mt-2 flex items-center gap-1.5 rounded-lg border border-stop px-4 py-2 text-sm font-medium text-stop hover:bg-stop hover:text-white disabled:opacity-60"
                        >
                            <Icon name="blocked" className="size-4" />
                            Decline
                        </button>
                    </>
                )}
            </Form>
        </details>
    );
}

function Diff({ patch }: { patch: string }) {
    const lineClass = (line: string) => {
        if (line.startsWith('+++') || line.startsWith('---')) return 'text-muted';
        if (line.startsWith('diff --git')) return 'mt-3 bg-paper font-semibold first:mt-0';
        if (line.startsWith('@@')) return 'text-sign';
        if (line.startsWith('+')) return 'bg-sign/10 text-sign-deep';
        if (line.startsWith('-')) return 'bg-stop/10 text-stop';
        return '';
    };

    return (
        <pre className="overflow-x-auto rounded-lg border border-rule bg-white py-2 font-mono text-xs leading-5">
            {patch.split('\n').map((line, index) => (
                <div key={index} className={`px-4 ${lineClass(line)}`}>
                    {line || ' '}
                </div>
            ))}
        </pre>
    );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs text-muted">{label}</dt>
            <dd className="mt-0.5">{children}</dd>
        </div>
    );
}

function roleName(role: string) {
    return role.replace('_', ' ');
}

function NeededApprovals({ requirement }: { requirement: Requirement }) {
    const more = requirement.approvals - (requirement.have ?? 0);
    return (
        <>
            {more} more approval{more === 1 ? '' : 's'}
            {requirement.role && <> from a {roleName(requirement.role)}</>}, for {requirement.reason}{' '}
            <span className="text-muted">
                ({requirement.have ?? 0} of {requirement.approvals}, {requirement.level} rules)
            </span>
        </>
    );
}

const tierStyles: Record<Risk['tier'], string> = {
    low: 'bg-sign/10 text-sign-deep',
    medium: 'bg-amber/20 text-ink',
    high: 'bg-stop/10 text-stop',
};

const severityStyles: Record<Severity, string> = {
    low: 'bg-sign/10 text-sign-deep',
    medium: 'bg-amber/20 text-ink',
    high: 'bg-stop/10 text-stop',
    critical: 'bg-stop text-white',
};

function ReviewerVerdicts({ reviews }: { reviews: Verdict[] }) {
    return (
        <>
            <p className="mt-4 border-t border-rule pt-3 font-medium">What the reviewers found</p>
            <p className="text-xs text-muted">
                AI reviewers can only add points and approvals. They never approve or lower anything.
            </p>
            <ul className="mt-2 space-y-3">
                {reviews.map((verdict) => (
                    <li key={verdict.reviewer}>
                        <p>
                            <span className="font-medium">{verdict.reviewer}</span>{' '}
                            {verdict.failure ? (
                                <span className="text-stop">gave no verdict: {verdict.failure}.</span>
                            ) : verdict.findings.length === 0 ? (
                                <span className="text-muted">found nothing.</span>
                            ) : (
                                <span className="text-muted">
                                    found {verdict.findings.length} problem{verdict.findings.length === 1 ? '' : 's'}:
                                </span>
                            )}
                        </p>
                        {verdict.findings.length > 0 && (
                            <ul className="mt-1 space-y-1">
                                {verdict.findings.map((finding, index) => (
                                    <li key={index} className="flex gap-3">
                                        <span
                                            className={`h-fit w-16 shrink-0 rounded px-1.5 py-0.5 text-center text-xs font-medium ${severityStyles[finding.severity]}`}
                                        >
                                            {finding.severity}
                                        </span>
                                        <span className="whitespace-pre-line">
                                            {finding.message}
                                            {finding.path && (
                                                <span className="ml-1 font-mono text-xs text-muted">
                                                    {finding.path}
                                                    {finding.line ? `:${finding.line}` : ''}
                                                </span>
                                            )}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </li>
                ))}
            </ul>
        </>
    );
}

function RiskSection({ risk }: { risk: Risk }) {
    return (
        <Section
            title="Risk and required approvals"
            aside={<span className="font-mono text-xs text-muted">{risk.model}</span>}
        >
            <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                <p className="flex flex-wrap items-baseline gap-2">
                    <span className="text-2xl font-semibold">{risk.score}</span>
                    <span className={`rounded px-2 py-0.5 text-xs font-medium ${tierStyles[risk.tier]}`}>
                        {risk.tier} risk
                    </span>
                    <span className="text-muted">Every point comes from one of these:</span>
                </p>
                <ul className="mt-3 space-y-1">
                    {risk.factors.map((factor, index) => (
                        <li key={`${factor.name}-${index}`} className="flex gap-3">
                            <span className="w-8 shrink-0 text-right font-mono">+{factor.points}</span>
                            <span>
                                {factor.reason}
                                {factor.paths.length > 0 && (
                                    <span className="ml-1 font-mono text-xs text-muted">{factor.paths.join(', ')}</span>
                                )}
                            </span>
                        </li>
                    ))}
                </ul>
                {risk.reviews && risk.reviews.length > 0 && <ReviewerVerdicts reviews={risk.reviews} />}
                <p className="mt-4 border-t border-rule pt-3 font-medium">Approvals the rules require</p>
                <ul className="mt-1 space-y-1">
                    {risk.requirements.map((requirement, index) => (
                        <li key={index}>
                            {requirement.approvals} approval{requirement.approvals === 1 ? '' : 's'}
                            {requirement.role && <> from a {roleName(requirement.role)}</>}, for {requirement.reason}{' '}
                            <span className="text-muted">({requirement.level} rules)</span>
                        </li>
                    ))}
                </ul>
            </div>
        </Section>
    );
}

function ReviewSection({ review }: { review: Review }) {
    const rules = review.branch_rules;
    return (
        <Section title="Who else must review">
            <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                {review.codeowners ? (
                    <>
                        <p className="mb-2 text-muted">
                            From <code className="font-mono">{review.codeowners}</code> at the base commit.
                        </p>
                        <ul className="space-y-1">
                            {review.owners.map((owned) => (
                                <li key={owned.path} className="flex flex-wrap justify-between gap-2">
                                    <code className="font-mono text-xs">{owned.path}</code>
                                    <span>
                                        {owned.owners.length > 0 ? (
                                            owned.owners.join(', ')
                                        ) : (
                                            <span className="text-muted">no owner</span>
                                        )}
                                        {owned.optional && <span className="ml-1 text-muted">(optional)</span>}
                                    </span>
                                </li>
                            ))}
                        </ul>
                        {review.problems.length > 0 && (
                            <p className="mt-2 text-stop">Problems in the file: {review.problems.join('; ')}</p>
                        )}
                    </>
                ) : (
                    <p className="text-muted">No CODEOWNERS file at the base commit.</p>
                )}
                {rules && (
                    <p className="mt-3 border-t border-rule pt-3">
                        {rules.readable ? (
                            <>
                                <code className="font-mono">{rules.branch}</code> requires{' '}
                                {rules.required_approvals ?? 0} approving review
                                {rules.required_approvals === 1 ? '' : 's'}
                                {rules.code_owner_review && ', a code owner review'}
                                {rules.required_checks.length > 0 && (
                                    <> and the checks {rules.required_checks.join(', ')}</>
                                )}
                                .{rules.note && <span className="text-muted"> {rules.note}.</span>}
                            </>
                        ) : (
                            <span className="text-muted">
                                Could not read the rules for <code className="font-mono">{rules.branch}</code>
                                {rules.note && <>: {rules.note}</>}. The code host still enforces them.
                            </span>
                        )}
                    </p>
                )}
            </div>
        </Section>
    );
}

const fileFates = { kept: 'kept', changed: 'changed again', undone: 'undone' } as const;

function AuditNote({ audit }: { audit: Audit }) {
    const notKept = audit.files.filter((file) => file.fate !== 'kept');
    const when = `${audit.days_after_merge} days after the merge`;
    return (
        <div
            className={`mb-6 rounded border px-4 py-3 text-sm ${audit.fate === 'kept' ? 'border-rule bg-white' : 'border-amber/60 bg-amber/10'}`}
        >
            {audit.fate === 'kept' && (
                <p>
                    Still on <code className="font-mono">{audit.branch}</code> as approved, {when}.
                </p>
            )}
            {audit.fate === 'reverted' && (
                <p>
                    Reverted: every file was back as it was on <code className="font-mono">{audit.branch}</code>, {when}
                    .
                </p>
            )}
            {audit.fate === 'reworked' && (
                <p>
                    Reworked on <code className="font-mono">{audit.branch}</code> within {audit.days_after_merge} days
                    of the merge:
                </p>
            )}
            {audit.fate === 'reworked' && (
                <ul className="mt-1 list-disc pl-5 font-mono text-xs">
                    {notKept.map((file) => (
                        <li key={file.path}>
                            {file.path} <span className="font-sans text-muted">{fileFates[file.fate]}</span>
                        </li>
                    ))}
                </ul>
            )}
            <p className="mt-1 text-xs text-muted">
                Read at <Hash value={audit.tip} length={10} />. Audits only report; they never change the rules.
            </p>
        </div>
    );
}

function ModelSection({ run, gateway }: { run: AgentRun; gateway: GatewayRequest[] }) {
    const refused = gateway.filter((request) => request.refused);
    return (
        <Section title="Model">
            <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                <p>
                    Routed to <strong>{run.route}</strong>.{' '}
                    {run.settled_at
                        ? `Charged $${(run.budget_spent_cents / 100).toFixed(2)} of the $${(run.budget_reserved_cents / 100).toFixed(2)} reserved.`
                        : `$${(run.budget_reserved_cents / 100).toFixed(2)} reserved.`}{' '}
                    {gateway.length} request{gateway.length === 1 ? '' : 's'} through the gateway
                    {refused.length > 0 && <span className="text-stop">, {refused.length} refused</span>}.
                </p>
                <ul className="mt-2 space-y-0.5 text-xs text-muted">
                    {(run.routing ?? []).map((considered) => (
                        <li key={considered.route}>
                            <span className={considered.passed ? '' : 'font-medium text-sign'}>{considered.route}</span>{' '}
                            · estimate ${(considered.estimate_cents / 100).toFixed(2)} · {considered.passed ?? 'chosen'}
                        </li>
                    ))}
                </ul>
                {refused.length > 0 && (
                    <ul className="mt-2 border-t border-rule pt-2 font-mono text-xs text-stop">
                        {refused.map((request) => (
                            <li key={request.id}>
                                {request.method} {request.path}: {request.refused}
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        </Section>
    );
}
