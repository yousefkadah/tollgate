import { Form, Link } from '@inertiajs/react';

import Layout from '../../components/Layout';
import { RulesSummary } from '../../components/rules/summary';
import type { Organization, RulePack, RuleSet } from '../../types';

export default function Index({
    ruleSets,
    packs,
    organizations,
}: {
    ruleSets: RuleSet[];
    packs: RulePack[];
    organizations: Organization[];
}) {
    return (
        <Layout title="Rules">
            <h1 className="mb-2 text-2xl font-semibold">Rules</h1>
            <p className="mb-6 max-w-2xl text-sm text-muted">
                Each level can only add restrictions: organization rules apply everywhere, then team rules, then
                repository rules. Every version is immutable and needs a second admin to take effect.
            </p>
            <ul className="rounded-lg border border-rule bg-white">
                {ruleSets.map((set) => (
                    <li
                        key={set.id}
                        className="flex items-center justify-between border-b border-rule px-4 py-3 last:border-0"
                    >
                        <Link href={`/rule-sets/${set.id}`} className="font-medium text-sign hover:underline">
                            {set.name}
                        </Link>
                        <span className="text-sm text-muted">
                            {set.level}
                            {set.team ? ` · ${set.team}` : ''}
                        </span>
                    </li>
                ))}
                {ruleSets.length === 0 && <li className="px-4 py-6 text-center text-muted">No rule sets yet.</li>}
            </ul>

            <h2 className="mt-10 mb-2 text-lg font-semibold">Rule packs</h2>
            <p className="mb-4 max-w-2xl text-sm text-muted">
                Ready-made organization rules for a kind of work. Adding one proposes it as a rule set of its own: it
                only adds restrictions, and takes effect when a second admin approves it.
            </p>
            <ul className="grid gap-4 md:grid-cols-2">
                {packs.map((pack) => (
                    <li key={pack.slug} className="flex flex-col rounded-lg border border-rule bg-white p-4">
                        <h3 className="font-medium">{pack.name}</h3>
                        <p className="mt-1 text-sm text-muted">{pack.summary}</p>
                        <details className="mt-3 text-sm">
                            <summary className="cursor-pointer text-sign">What it sets</summary>
                            <div className="mt-2 rounded-lg bg-paper/60 px-3 py-1">
                                <RulesSummary document={pack.rules} compact />
                            </div>
                        </details>
                        <div className="mt-auto flex flex-wrap gap-2 pt-4">
                            {organizations.map((organization) => (
                                <Form
                                    key={organization.id}
                                    action={`/organizations/${organization.id}/rule-packs`}
                                    method="post"
                                >
                                    {({ errors, processing }) => (
                                        <>
                                            <input type="hidden" name="pack" value={pack.slug} />
                                            <button
                                                type="submit"
                                                disabled={processing}
                                                className="rounded border border-rule px-3 py-1 text-sm hover:bg-paper disabled:opacity-60"
                                            >
                                                Add to {organization.name}
                                            </button>
                                            {errors.pack && <p className="mt-1 text-sm text-stop">{errors.pack}</p>}
                                        </>
                                    )}
                                </Form>
                            ))}
                        </div>
                    </li>
                ))}
            </ul>
        </Layout>
    );
}
