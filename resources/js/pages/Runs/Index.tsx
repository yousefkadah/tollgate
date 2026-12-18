import { Link } from '@inertiajs/react';

import Layout, { Badge, Hash } from '../../components/Layout';
import type { AgentRun, Project } from '../../types';

interface Props {
    runs: AgentRun[];
    projects: Project[];
}

export default function Index({ runs, projects }: Props) {
    const projectName = (id: number) => projects.find((p) => p.id === id)?.name ?? `#${id}`;

    return (
        <Layout title="Runs">
            <div className="mb-6 flex items-center justify-between">
                <h1 className="text-2xl font-semibold">Runs</h1>
                <Link
                    href="/runs/create"
                    className="rounded bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep"
                >
                    Start a run
                </Link>
            </div>
            {runs.length === 0 ? (
                <p className="rounded border border-dashed border-rule bg-white p-8 text-center text-muted">
                    No runs yet. Start one with <code className="font-mono">laravel tollgate:run</code> or{' '}
                    <code className="font-mono">POST /api/runs</code>.
                </p>
            ) : (
                <table className="w-full overflow-hidden rounded-lg border border-rule bg-white text-sm">
                    <thead className="bg-paper text-left text-xs text-muted uppercase">
                        <tr>
                            <th className="px-4 py-2">Run</th>
                            <th className="px-4 py-2">Ticket</th>
                            <th className="px-4 py-2">Project</th>
                            <th className="px-4 py-2">Mode</th>
                            <th className="px-4 py-2">Status</th>
                            <th className="px-4 py-2">Candidate</th>
                        </tr>
                    </thead>
                    <tbody>
                        {runs.map((run) => (
                            <tr key={run.id} className="border-t border-rule">
                                <td className="px-4 py-2">
                                    <Link href={`/runs/${run.id}`} className="font-medium text-sign hover:underline">
                                        #{run.id}
                                    </Link>
                                </td>
                                <td className="max-w-md truncate px-4 py-2">{run.ticket}</td>
                                <td className="px-4 py-2">{projectName(run.project_id)}</td>
                                <td className="px-4 py-2">{run.mode}</td>
                                <td className="px-4 py-2">
                                    <Badge value={run.status} />
                                </td>
                                <td className="px-4 py-2">
                                    <Hash value={run.candidate_hash} />
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </Layout>
    );
}
