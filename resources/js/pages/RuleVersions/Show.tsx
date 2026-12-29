import { Form, Link } from '@inertiajs/react';

import Layout, { Hash, Section } from '../../components/Layout';
import { Icon, type IconName } from '../../components/icons';
import Listening from '../../components/rules/Listening';
import { WouldStop } from '../../components/rules/WouldStop';
import { type Reach, counted } from '../../components/rules/reach';
import { ChangeList, RulesSummary, changes as settingChanges } from '../../components/rules/summary';
import type { RuleDocument, RuleSet, RuleStatus, RuleVersion } from '../../types';

const looks: Record<RuleStatus, { icon: IconName | null; mark: string; label: string }> = {
    active: { icon: 'check', mark: 'bg-sign text-white', label: 'In force' },
    pending: { icon: 'waiting', mark: 'bg-amber text-ink', label: 'Waiting for a second admin' },
    shadow: { icon: 'shadow', mark: 'border-2 border-dashed border-muted bg-white text-muted', label: 'In shadow' },
    retired: { icon: null, mark: 'bg-rule text-muted', label: 'Replaced' },
};

interface Props {
    ruleSet: RuleSet;
    version: RuleVersion;
    comparedWith: number | null;
    before: RuleDocument | null;
    after: RuleDocument;
    changes: { op: ' ' | '-' | '+'; text: string }[];
    intact: boolean;
    canApprove: boolean;
    /** Whether one person is the whole organization, and so approves their own rules. */
    alone: boolean;
    approval: { by: string | null; self_approved: boolean; at: string | null } | null;
    /** The projects it is for, if its limit on the code's sensitivity would stop the runs of any. */
    reach: Reach | null;
    shadow: ShadowReport | null;
    /** The projects Tollgate proposes work for from production, now that this version is in force. */
    listening: { id: number; name: string }[];
}

interface ShadowReport {
    checked: number;
    would_block: number;
    examples: [number, string[]][];
}

export default function Show({
    ruleSet,
    version,
    comparedWith,
    before,
    after,
    changes,
    intact,
    canApprove,
    alone,
    approval,
    reach,
    shadow,
    listening,
}: Props) {
    const changed = settingChanges(before, after);
    const look = looks[version.status];

    return (
        <Layout title={`${ruleSet.name} v${version.number}`}>
            <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
                <div>
                    <p className="text-sm text-muted">
                        <Link href={`/rule-sets/${ruleSet.id}`} className="hover:underline">
                            {ruleSet.name}
                        </Link>{' '}
                        / v{version.number}
                    </p>
                    <h1 className="mt-1 flex items-center gap-3 text-2xl font-semibold">
                        <span
                            className={`flex size-9 items-center justify-center rounded-full ${look.mark}`}
                            aria-hidden="true"
                        >
                            {look.icon ? <Icon name={look.icon} className="size-5" /> : '·'}
                        </span>
                        Version {version.number}
                        {version.shadow && <span className="text-base font-normal text-muted">(shadow)</span>}
                    </h1>
                    <p className="mt-1 flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted">
                        <span>
                            Fingerprint <Hash value={version.fingerprint} length={16} />
                        </span>
                        {version.policy_commit && (
                            <span className="flex items-center gap-1.5">
                                <Icon name="branch" className="size-3.5" />
                                Drafted from the policy repository at <Hash value={version.policy_commit} />
                            </span>
                        )}
                    </p>
                </div>
                <span className="rounded-full border border-rule bg-white px-3 py-1 text-sm">
                    {alone && version.status === 'pending' ? 'Waiting for you' : look.label}
                </span>
            </div>

            {!intact && (
                <p className="mb-6 flex items-center gap-2 rounded-xl border border-stop/40 bg-stop/10 px-4 py-3 text-sm text-stop">
                    <Icon name="warning" />
                    This version no longer matches its fingerprint: it was edited after it was proposed. Runs refuse it.
                </p>
            )}

            {approval && (
                <p
                    className={`mb-6 flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl border px-4 py-3 text-sm ${approval.self_approved ? 'border-amber/60 bg-amber/10' : 'border-sign/40 bg-tint/40'}`}
                >
                    <Icon
                        name={approval.self_approved ? 'warning' : 'people'}
                        className={`size-4 ${approval.self_approved ? '' : 'text-sign'}`}
                    />
                    <span className="font-medium">
                        {approval.self_approved ? 'Self-approved' : 'Approved by a second admin'}
                    </span>
                    <span className="text-muted">
                        {approval.by ?? 'Someone who has left'}
                        {approval.self_approved && ' proposed and approved it, alone in the organization then'}
                        {approval.at && <> · {new Date(approval.at).toLocaleString()}</>}
                    </span>
                </p>
            )}

            <Listening projects={listening} />

            {shadow && (
                <Section title="In shadow mode">
                    <div className="rounded-xl border border-dashed border-rule bg-white p-4 text-sm shadow-sm">
                        <div className="flex flex-wrap items-baseline justify-between gap-2">
                            <p>
                                Checked against <strong>{shadow.checked}</strong> run{shadow.checked === 1 ? '' : 's'}{' '}
                                so far. It would have stopped <strong>{shadow.would_block}</strong>.
                            </p>
                            <p className="text-xs text-muted">
                                {shadow.checked === 0
                                    ? 'Nothing checked yet'
                                    : `${Math.round((shadow.would_block * 100) / shadow.checked)}% would have stopped`}
                            </p>
                        </div>
                        <div
                            className="mt-2 h-2.5 rounded-full bg-paper"
                            role="img"
                            aria-label={`Would have stopped ${shadow.would_block} of ${shadow.checked} runs`}
                        >
                            <div
                                className="h-2.5 rounded-full bg-stop"
                                style={{
                                    width: `${shadow.checked === 0 ? 0 : (shadow.would_block * 100) / shadow.checked}%`,
                                }}
                            />
                        </div>
                        {shadow.examples.length > 0 && (
                            <ul className="mt-2 space-y-1 border-t border-rule pt-2 text-xs">
                                {shadow.examples.map(([run, violations]) => (
                                    <li key={run} className="flex items-start gap-1.5">
                                        <Icon name="blocked" className="mt-0.5 size-3.5 text-stop" />
                                        <Link href={`/runs/${run}`} className="font-medium hover:underline">
                                            Run #{run}
                                        </Link>
                                        : <span className="font-mono text-stop">{violations.join('; ')}</span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </div>
                </Section>
            )}

            {reach && <WouldStop reach={reach} inShadow={version.shadow} />}

            {canApprove && (
                <Form
                    action={`/rule-versions/${version.id}/approval`}
                    method="post"
                    className="mb-8 rounded-xl border-2 border-amber bg-white p-5 shadow-sm"
                >
                    {({ processing }) => (
                        <div className="flex flex-wrap items-center justify-between gap-4">
                            <p className="flex items-center gap-3 text-sm">
                                <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-amber text-ink">
                                    <Icon name="waiting" />
                                </span>
                                <span>
                                    {alone
                                        ? 'You are the only person here, so you approve your own change. It is marked as self-approved. '
                                        : 'You are the second admin. '}
                                    Approving makes this version{' '}
                                    {version.shadow ? 'run in shadow mode' : 'the one in force'}.
                                </span>
                            </p>
                            <button
                                type="submit"
                                disabled={processing}
                                className="flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                            >
                                <Icon name="check" />
                                {reach && !version.shadow
                                    ? `Approve and stop ${counted(reach.projects.filter((project) => project.stopped))}`
                                    : 'Approve'}
                            </button>
                        </div>
                    )}
                </Form>
            )}

            <Section
                title={comparedWith ? `Changes from v${comparedWith}` : 'First version'}
                aside={
                    <span className="flex flex-wrap gap-2">
                        <Link
                            href={`/rule-versions/${version.id}/replay`}
                            className="flex items-center gap-1.5 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm text-sign hover:border-sign"
                        >
                            <Icon name="reverted" className="size-3.5" />
                            Replay against the last 30 days
                        </Link>
                        <a
                            href={`/rule-versions/${version.id}/file`}
                            download
                            className="flex items-center gap-1.5 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm text-sign hover:border-sign"
                        >
                            <Icon name="download" className="size-3.5" />
                            Download as a file
                        </a>
                    </span>
                }
            >
                <div className="rounded-xl border border-rule bg-white px-5 py-2">
                    <ChangeList
                        items={changed}
                        empty={
                            comparedWith
                                ? 'No setting changed. The exact differences are in the document below.'
                                : 'This version adds no rules.'
                        }
                    />
                </div>
                <details className="mt-3 text-sm">
                    <summary className="cursor-pointer text-muted hover:text-ink">
                        The exact document, line by line
                    </summary>
                    <pre className="mt-2 overflow-x-auto rounded-lg border border-rule bg-white py-2 font-mono text-xs leading-5">
                        {changes.map((line, index) => (
                            <div
                                key={index}
                                className={`px-4 ${line.op === '+' ? 'bg-sign/10 text-sign-deep' : line.op === '-' ? 'bg-stop/10 text-stop' : ''}`}
                            >
                                {line.op} {line.text}
                            </div>
                        ))}
                    </pre>
                </details>
            </Section>

            <Section title="All the rules in this version">
                <div className="rounded-xl border border-rule bg-white px-5 py-2">
                    <RulesSummary document={after} />
                </div>
            </Section>
        </Layout>
    );
}
