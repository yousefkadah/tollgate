import { Link } from '@inertiajs/react';

import Layout from '../../components/Layout';
import type { RuleSet } from '../../types';

export default function Index({ ruleSets }: { ruleSets: RuleSet[] }) {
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
        </Layout>
    );
}
