import { Form, Link } from '@inertiajs/react';

import Layout from '../../components/Layout';
import type { RuleSet } from '../../types';

export default function Create({ ruleSet, document }: { ruleSet: RuleSet; document: string }) {
    return (
        <Layout title={`Propose ${ruleSet.name}`}>
            <p className="text-sm text-muted">
                <Link href={`/rule-sets/${ruleSet.id}`} className="hover:underline">
                    {ruleSet.name}
                </Link>{' '}
                / new version
            </p>
            <h1 className="mt-1 mb-2 text-2xl font-semibold">Propose a new version</h1>
            <p className="mb-6 max-w-2xl text-sm text-muted">
                Fields: <code className="font-mono">writable</code>, <code className="font-mono">protected</code>,{' '}
                <code className="font-mono">max_changed_files</code>, <code className="font-mono">checks</code>,{' '}
                <code className="font-mono">agents</code>, <code className="font-mono">models</code>,{' '}
                <code className="font-mono">data_class</code>, <code className="font-mono">sandboxes</code>,{' '}
                <code className="font-mono">budget_cents</code>,{' '}
                <code className="font-mono">requester_may_approve</code>, <code className="font-mono">review</code> and{' '}
                <code className="font-mono">improvements</code>. Nothing changes until a second admin approves.
            </p>
            <Form action={`/rule-sets/${ruleSet.id}/versions`} method="post">
                {({ errors, processing }) => (
                    <>
                        <label htmlFor="document" className="mb-1 block text-sm font-medium">
                            Rule document (JSON)
                        </label>
                        <textarea
                            id="document"
                            name="document"
                            defaultValue={document}
                            rows={22}
                            spellCheck={false}
                            className="w-full rounded border border-rule bg-white p-3 font-mono text-sm"
                        />
                        {errors.document && <p className="mt-1 text-sm text-stop">{errors.document}</p>}
                        <label className="mt-4 flex items-center gap-2 text-sm">
                            <input type="checkbox" name="shadow" value="1" />
                            Run in shadow mode: report what it would block without enforcing it
                        </label>
                        <button
                            type="submit"
                            disabled={processing}
                            className="mt-6 rounded bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                        >
                            Propose
                        </button>
                    </>
                )}
            </Form>
        </Layout>
    );
}
