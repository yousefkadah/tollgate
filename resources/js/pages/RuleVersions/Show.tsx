import { Form, Link } from '@inertiajs/react';

import Layout, { Badge, Hash, Section } from '../../components/Layout';
import { ChangeList, RulesSummary, changes as settingChanges } from '../../components/rules/summary';
import type { RuleDocument, RuleSet, RuleVersion } from '../../types';

interface Props {
    ruleSet: RuleSet;
    version: RuleVersion;
    comparedWith: number | null;
    before: RuleDocument | null;
    after: RuleDocument;
    changes: { op: ' ' | '-' | '+'; text: string }[];
    intact: boolean;
    canApprove: boolean;
    shadow: ShadowReport | null;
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
    shadow,
}: Props) {
    const changed = settingChanges(before, after);

    return (
        <Layout title={`${ruleSet.name} v${version.number}`}>
            <div className="mb-6 flex items-start justify-between gap-4">
                <div>
                    <p className="text-sm text-muted">
                        <Link href={`/rule-sets/${ruleSet.id}`} className="hover:underline">
                            {ruleSet.name}
                        </Link>{' '}
                        / v{version.number}
                    </p>
                    <h1 className="mt-1 text-2xl font-semibold">
                        Version {version.number}{' '}
                        {version.shadow && <span className="text-base text-muted">(shadow)</span>}
                    </h1>
                    <p className="mt-1 text-sm text-muted">
                        Fingerprint <Hash value={version.fingerprint} length={16} />
                    </p>
                </div>
                <Badge value={version.status} />
            </div>

            {!intact && (
                <p className="mb-6 rounded border border-stop/40 bg-stop/10 px-4 py-3 text-sm text-stop">
                    This version no longer matches its fingerprint: it was edited after it was proposed. Runs refuse it.
                </p>
            )}

            {shadow && (
                <Section title="In shadow mode">
                    <div className="rounded-lg border border-rule bg-white p-4 text-sm">
                        <p>
                            Checked against <strong>{shadow.checked}</strong> run{shadow.checked === 1 ? '' : 's'} so
                            far. It would have stopped <strong>{shadow.would_block}</strong>.
                        </p>
                        {shadow.examples.length > 0 && (
                            <ul className="mt-2 space-y-1 border-t border-rule pt-2 text-xs">
                                {shadow.examples.map(([run, violations]) => (
                                    <li key={run}>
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

            {canApprove && (
                <Form
                    action={`/rule-versions/${version.id}/approval`}
                    method="post"
                    className="mb-8 rounded-lg border-2 border-amber bg-white p-5"
                >
                    {({ processing }) => (
                        <div className="flex items-center justify-between gap-4">
                            <p className="text-sm">
                                You are the second admin. Approving makes this version{' '}
                                {version.shadow ? 'run in shadow mode' : 'the one in force'}.
                            </p>
                            <button
                                type="submit"
                                disabled={processing}
                                className="rounded bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                            >
                                Approve
                            </button>
                        </div>
                    )}
                </Form>
            )}

            <Section
                title={comparedWith ? `Changes from v${comparedWith}` : 'First version'}
                aside={
                    <Link href={`/rule-versions/${version.id}/replay`} className="text-sm text-sign hover:underline">
                        Replay against the last 30 days →
                    </Link>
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
