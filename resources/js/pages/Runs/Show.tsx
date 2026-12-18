import { Form, Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Layout, { Badge, Hash, Section } from '../../components/Layout';
import type { AgentRun, Project, RunEvent } from '../../types';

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
}

export default function Show({ run, project, requester, events, approvals, rules, patch, code, canApprove }: Props) {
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
                    <h1 className="mt-1 text-2xl font-semibold">{run.ticket}</h1>
                </div>
                <Badge value={run.status} />
            </div>

            {run.failure && (
                <p className="mb-6 rounded border border-stop/40 bg-stop/10 px-4 py-3 text-sm text-stop">
                    {run.failure}
                </p>
            )}

            {run.status === 'awaiting_approval' && code && (
                <ApprovalPanel runId={run.id} code={code} canApprove={canApprove} />
            )}

            <dl className="mb-8 grid grid-cols-2 gap-x-8 gap-y-3 rounded-lg border border-rule bg-white p-5 text-sm md:grid-cols-4">
                <Fact label="Project">{project.name}</Fact>
                <Fact label="Mode">{run.mode}</Fact>
                <Fact label="Agent">{run.agent}</Fact>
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

            {run.findings && (
                <Section title="Findings">
                    <pre className="overflow-x-auto rounded-lg border border-rule bg-white p-4 font-mono text-xs whitespace-pre-wrap">
                        {run.findings}
                    </pre>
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

function ApprovalPanel({ runId, code, canApprove }: { runId: number; code: string; canApprove: boolean }) {
    return (
        <section aria-labelledby="approve" className="mb-8 rounded-lg border-2 border-amber bg-white p-5">
            <h2 id="approve" className="text-lg font-semibold">
                Approve this exact change
            </h2>
            <p className="mt-1 text-sm text-muted">
                Read the diff and the verification below. Approval binds to this candidate only: any later change to the
                patch, the report or the rules voids it.
            </p>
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
                                Approve and deliver
                            </button>
                        </>
                    )}
                </Form>
            ) : (
                <p className="mt-3 text-sm">Your role cannot approve changes.</p>
            )}
        </section>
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
