import { Link } from '@inertiajs/react';

import Layout, { Badge, Hash } from '../../components/Layout';
import type { RuleSet, RuleVersion } from '../../types';

interface Props {
    ruleSet: RuleSet;
    versions: RuleVersion[];
    canPropose: boolean;
}

export default function Show({ ruleSet, versions, canPropose }: Props) {
    return (
        <Layout title={ruleSet.name}>
            <div className="mb-6 flex items-center justify-between">
                <div>
                    <p className="text-sm text-muted">
                        <Link href="/rule-sets" className="hover:underline">
                            Rules
                        </Link>{' '}
                        / {ruleSet.level}
                    </p>
                    <h1 className="mt-1 text-2xl font-semibold">{ruleSet.name}</h1>
                </div>
                {canPropose && (
                    <Link
                        href={`/rule-sets/${ruleSet.id}/versions/create`}
                        className="rounded bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep"
                    >
                        Propose a new version
                    </Link>
                )}
            </div>
            <table className="w-full rounded-lg border border-rule bg-white text-sm">
                <thead className="bg-paper text-left text-xs text-muted uppercase">
                    <tr>
                        <th className="px-4 py-2">Version</th>
                        <th className="px-4 py-2">Status</th>
                        <th className="px-4 py-2">Fingerprint</th>
                        <th className="px-4 py-2">Activated</th>
                    </tr>
                </thead>
                <tbody>
                    {versions.map((version) => (
                        <tr key={version.id} className="border-t border-rule">
                            <td className="px-4 py-2">
                                <Link
                                    href={`/rule-versions/${version.id}`}
                                    className="font-medium text-sign hover:underline"
                                >
                                    v{version.number}
                                </Link>
                                {version.shadow && <span className="ml-2 text-xs text-muted">shadow</span>}
                            </td>
                            <td className="px-4 py-2">
                                <Badge value={version.status} />
                            </td>
                            <td className="px-4 py-2">
                                <Hash value={version.fingerprint} />
                            </td>
                            <td className="px-4 py-2 text-muted">{version.activated_at ?? '—'}</td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </Layout>
    );
}
