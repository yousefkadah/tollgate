import { Link } from '@inertiajs/react';

import Layout, { Badge } from '../../components/Layout';
import type { ImprovementKind, ImprovementState, Provider } from '../../types';

interface Listed {
    id: number;
    project: string | null;
    kind: ImprovementKind;
    provider: Provider;
    reference: string;
    title: string;
    state: ImprovementState;
    hidden: number;
    agent_run_id: number | null;
    created_at: string;
}

const kinds: Record<ImprovementKind, string> = { test: 'Regression test' };

export default function Index({ improvements }: { improvements: Listed[] }) {
    return (
        <Layout title="Proposals">
            <h1 className="mb-2 text-2xl font-semibold">Proposals</h1>
            <p className="mb-6 max-w-3xl text-sm text-muted">
                Improvements Tollgate proposes from production signals, such as a regression test for an error Sentry
                resolved. Nothing runs until someone reads a proposal and starts it, and the run goes through the same
                rules, checks and approvals as any other, changing only the paths the rules give that kind of proposal.
            </p>
            {improvements.length === 0 ? (
                <p className="rounded border border-dashed border-rule bg-white p-8 text-center text-muted">
                    No proposals yet. A project needs a Sentry project (
                    <code className="font-mono">tollgate:signals</code>) and rules whose{' '}
                    <code className="font-mono">improvements.tests</code> names where tests may be written.
                </p>
            ) : (
                <table className="w-full overflow-hidden rounded-lg border border-rule bg-white text-sm">
                    <thead className="bg-paper text-left text-xs text-muted uppercase">
                        <tr>
                            <th className="px-4 py-2">Proposal</th>
                            <th className="px-4 py-2">Signal</th>
                            <th className="px-4 py-2">Project</th>
                            <th className="px-4 py-2">State</th>
                            <th className="px-4 py-2">Run</th>
                        </tr>
                    </thead>
                    <tbody>
                        {improvements.map((improvement) => (
                            <tr key={improvement.id} className="border-t border-rule">
                                <td className="px-4 py-2">
                                    <Link
                                        href={`/improvements/${improvement.id}`}
                                        className="font-medium text-sign hover:underline"
                                    >
                                        {kinds[improvement.kind]} for {improvement.reference}
                                    </Link>
                                    {improvement.hidden > 0 && (
                                        <span className="ml-2 rounded bg-stop/10 px-1.5 py-0.5 text-xs whitespace-nowrap text-stop">
                                            hidden text
                                        </span>
                                    )}
                                </td>
                                <td className="max-w-md truncate px-4 py-2">{improvement.title}</td>
                                <td className="px-4 py-2">{improvement.project ?? '—'}</td>
                                <td className="px-4 py-2">
                                    <Badge value={improvement.state} />
                                </td>
                                <td className="px-4 py-2">
                                    {improvement.agent_run_id ? (
                                        <Link
                                            href={`/runs/${improvement.agent_run_id}`}
                                            className="text-sign hover:underline"
                                        >
                                            #{improvement.agent_run_id}
                                        </Link>
                                    ) : (
                                        '—'
                                    )}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </Layout>
    );
}
