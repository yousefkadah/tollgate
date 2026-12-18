import { Link } from '@inertiajs/react';

import Layout, { Badge } from '../../components/Layout';
import type { RuleSet, RuleVersion } from '../../types';

interface Replay {
    run_id: number;
    ticket: string;
    passed_then: boolean;
    passes_now: boolean;
    violations: string[];
}

export default function ReplayPage({
    ruleSet,
    version,
    replays,
}: {
    ruleSet: RuleSet;
    version: RuleVersion;
    replays: Replay[];
}) {
    const newlyBlocked = replays.filter((r) => r.passed_then && !r.passes_now).length;
    const newlyAllowed = replays.filter((r) => !r.passed_then && r.passes_now).length;

    return (
        <Layout title={`Replay ${ruleSet.name} v${version.number}`}>
            <p className="text-sm text-muted">
                <Link href={`/rule-versions/${version.id}`} className="hover:underline">
                    {ruleSet.name} v{version.number}
                </Link>{' '}
                / replay
            </p>
            <h1 className="mt-1 mb-2 text-2xl font-semibold">Replay against the last 30 days</h1>
            <p className="mb-6 text-sm text-muted">
                {replays.length} runs replayed · {newlyBlocked} would now be blocked · {newlyAllowed} would now be
                allowed
            </p>
            <table className="w-full rounded-lg border border-rule bg-white text-sm">
                <thead className="bg-paper text-left text-xs text-muted uppercase">
                    <tr>
                        <th className="px-4 py-2">Run</th>
                        <th className="px-4 py-2">Then</th>
                        <th className="px-4 py-2">With this version</th>
                        <th className="px-4 py-2">Why</th>
                    </tr>
                </thead>
                <tbody>
                    {replays.map((replay) => (
                        <tr key={replay.run_id} className="border-t border-rule align-top">
                            <td className="px-4 py-2">
                                <Link href={`/runs/${replay.run_id}`} className="text-sign hover:underline">
                                    #{replay.run_id}
                                </Link>{' '}
                                {replay.ticket}
                            </td>
                            <td className="px-4 py-2">
                                <Badge value={replay.passed_then ? 'allowed' : 'rejected'} />
                            </td>
                            <td className="px-4 py-2">
                                <Badge value={replay.passes_now ? 'allowed' : 'rejected'} />
                            </td>
                            <td className="px-4 py-2 text-xs text-muted">{replay.violations.join('; ')}</td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </Layout>
    );
}
