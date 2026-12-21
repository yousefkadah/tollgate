import { Form, Link } from '@inertiajs/react';

import Layout, { Hash, Section } from '../../components/Layout';
import { Icon } from '../../components/icons';
import { PolicyFlow } from '../../components/rules/policy';
import { ChangeList, RulesSummary, changes as settingChanges } from '../../components/rules/summary';
import type { RuleDocument, RuleDraft, RuleSet } from '../../types';

interface Props {
    ruleSet: RuleSet;
    draft: RuleDraft;
    current: number | null;
    before: RuleDocument | null;
    after: RuleDocument;
    changes: { op: ' ' | '-' | '+'; text: string }[];
    repository: { repo: string; branch: string } | null;
    canPropose: boolean;
    /** Whether one person is the whole organization, and so approves their own rules. */
    alone: boolean;
}

const statuses = {
    open: { label: 'Waiting to be proposed', chip: 'border-amber bg-amber/10' },
    proposed: { label: 'Proposed', chip: 'border-sign bg-tint/60 text-sign-deep' },
    superseded: { label: 'Replaced by a later commit', chip: 'border-rule bg-paper text-muted' },
};

export default function Show({
    ruleSet,
    draft,
    current,
    before,
    after,
    changes,
    repository,
    canPropose,
    alone,
}: Props) {
    const changed = settingChanges(before, after);
    const status = statuses[draft.status];
    const read = new Date(draft.created_at).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });

    return (
        <Layout title={`Draft for ${ruleSet.name}`}>
            <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
                <div className="min-w-0">
                    <p className="text-sm text-muted">
                        <Link href="/rule-sets" className="hover:underline">
                            Rules
                        </Link>{' '}
                        /{' '}
                        <Link href={`/rule-sets/${ruleSet.id}`} className="hover:underline">
                            {ruleSet.name}
                        </Link>{' '}
                        / draft
                    </p>
                    <h1 className="mt-1 flex items-center gap-3 text-2xl font-semibold">
                        <span
                            className="flex size-9 items-center justify-center rounded-full bg-tint text-sign"
                            aria-hidden="true"
                        >
                            <Icon name="branch" className="size-5" />
                        </span>
                        A draft from the policy repository
                    </h1>
                    <p className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted">
                        {repository && (
                            <span className="font-mono">
                                {repository.repo} on {repository.branch}
                            </span>
                        )}
                        <span className="font-mono break-all">{draft.path}</span>
                        <span className="flex items-center gap-1.5">
                            <Icon name="commit" className="size-3.5" />
                            <Hash value={draft.source_commit} />
                        </span>
                        <span>Read {read}</span>
                    </p>
                </div>
                <span className={`rounded-full border px-3 py-1 text-sm ${status.chip}`}>{status.label}</span>
            </div>

            <div className="mb-6 rounded-xl border border-rule bg-white p-4 shadow-sm">
                <PolicyFlow at={draft.status === 'open' ? 2 : 3} stopped={draft.status !== 'open'} alone={alone} />
            </div>

            {draft.status === 'open' && canPropose && (
                <Form
                    action={`/rule-drafts/${draft.id}/proposal`}
                    method="post"
                    className="mb-8 rounded-xl border-2 border-amber bg-white p-5 shadow-sm"
                >
                    {({ processing }) => (
                        <div className="flex flex-wrap items-center justify-between gap-4">
                            <div className="text-sm">
                                <p className="flex items-center gap-3">
                                    <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-amber text-ink">
                                        <Icon name="waiting" />
                                    </span>
                                    <span>
                                        Proposing makes this a version waiting for{' '}
                                        {alone ? 'your approval' : 'a second admin'}, exactly as the repository wrote
                                        it. Nothing changes until {alone ? 'you' : 'they'} approve it.
                                    </span>
                                </p>
                                <label className="mt-3 ml-11 flex items-center gap-2 text-muted">
                                    <input type="checkbox" name="shadow" value="1" className="accent-sign" />
                                    Run it in shadow first: checked on every run and reported, not enforced
                                </label>
                            </div>
                            <button
                                type="submit"
                                disabled={processing}
                                className="flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                            >
                                <Icon name="people" />
                                Propose this version
                            </button>
                        </div>
                    )}
                </Form>
            )}
            {draft.status === 'open' && !canPropose && (
                <p className="mb-8 rounded-xl border border-rule bg-white px-4 py-3 text-sm text-muted">
                    A chief engineer proposes drafts; a second admin then approves them.
                </p>
            )}
            {draft.status === 'proposed' && draft.rule_version_id && (
                <p className="mb-8 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-sign/40 bg-tint/40 px-4 py-3 text-sm">
                    <span className="flex items-center gap-2">
                        <Icon name="check" className="text-sign" />
                        This draft was proposed as a rule version.
                    </span>
                    <Link
                        href={`/rule-versions/${draft.rule_version_id}`}
                        className="font-medium text-sign hover:underline"
                    >
                        See the version
                    </Link>
                </p>
            )}
            {draft.status === 'superseded' && (
                <p className="mb-8 rounded-xl border border-rule bg-paper/60 px-4 py-3 text-sm text-muted">
                    The repository changed or removed this file again before anyone proposed this draft, so it no longer
                    says what the repository does.
                </p>
            )}

            <Section title={current ? `What it changes from v${current}, in force now` : 'Nothing is in force yet'}>
                <div className="rounded-xl border border-rule bg-white px-5 py-2">
                    <ChangeList
                        items={changed}
                        empty={
                            current
                                ? 'No setting changed. The exact differences are in the document below.'
                                : 'This draft adds no rules.'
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

            <Section title="All the rules in this draft">
                <div className="rounded-xl border border-rule bg-white px-5 py-2">
                    <RulesSummary document={after} />
                </div>
            </Section>
        </Layout>
    );
}
