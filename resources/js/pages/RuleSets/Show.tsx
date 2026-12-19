import { Link } from '@inertiajs/react';

import Layout, { Hash } from '../../components/Layout';
import { Icon, type IconName } from '../../components/icons';
import type { RuleSet, RuleStatus, RuleVersion } from '../../types';

interface Props {
    ruleSet: RuleSet;
    versions: RuleVersion[];
    canPropose: boolean;
}

const statuses: Record<RuleStatus, { label: string; node: string; icon: IconName | null; card: string }> = {
    active: {
        label: 'In force',
        node: 'bg-sign text-white',
        icon: 'check',
        card: 'border-sign/60 ring-2 ring-sign/10',
    },
    pending: {
        label: 'Waiting for a second admin',
        node: 'border-2 border-amber bg-white text-ink',
        icon: 'waiting',
        card: 'border-amber/60',
    },
    shadow: {
        label: 'In shadow: checked on every run and reported, not enforced',
        node: 'border-2 border-dashed border-muted bg-white text-muted',
        icon: 'shadow',
        card: 'border-dashed border-rule',
    },
    retired: { label: 'Replaced', node: 'bg-rule text-muted', icon: null, card: 'border-rule opacity-80' },
};

const day = (at: string) => new Date(at).toLocaleDateString([], { dateStyle: 'medium' });

export default function Show({ ruleSet, versions, canPropose }: Props) {
    return (
        <Layout title={ruleSet.name}>
            <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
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
                        className="rounded-md bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                    >
                        Propose a new version
                    </Link>
                )}
            </div>

            {versions.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    No versions yet. A proposed version takes effect once a second admin approves it.
                </p>
            ) : (
                <ol className="relative space-y-3" aria-label="Versions, newest first">
                    {versions.map((version, index) => {
                        const status = statuses[version.status];
                        return (
                            <li key={version.id} className="relative grid grid-cols-[2rem_1fr] gap-4">
                                {index < versions.length - 1 && (
                                    <span
                                        className="absolute top-8 -bottom-3 left-4 w-0.5 -translate-x-1/2 bg-rule"
                                        aria-hidden="true"
                                    />
                                )}
                                <span
                                    className={`relative z-10 mt-2 flex size-8 items-center justify-center rounded-full text-sm font-semibold ${status.node}`}
                                    aria-hidden="true"
                                >
                                    {status.icon ? <Icon name={status.icon} className="size-4" /> : '·'}
                                    {version.status === 'pending' && (
                                        <span className="absolute inset-0 animate-ping rounded-full border-2 border-amber opacity-40" />
                                    )}
                                </span>
                                <Link
                                    href={`/rule-versions/${version.id}`}
                                    className={`block rounded-xl border bg-white px-4 py-3 shadow-sm hover:shadow ${status.card}`}
                                >
                                    <span className="flex flex-wrap items-baseline justify-between gap-2">
                                        <span className="flex items-baseline gap-2">
                                            <span className="text-lg font-semibold text-sign">v{version.number}</span>
                                            {version.shadow && version.status === 'pending' && (
                                                <span className="text-xs text-muted">runs in shadow once approved</span>
                                            )}
                                        </span>
                                        <span className="text-sm font-medium">{status.label}</span>
                                    </span>
                                    <span className="mt-1 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
                                        <span>Proposed {day(version.created_at)}</span>
                                        {version.activated_at && (
                                            <span>
                                                {version.status === 'shadow' ? 'In shadow since' : 'Approved'}{' '}
                                                {day(version.activated_at)}
                                            </span>
                                        )}
                                        <span>
                                            Fingerprint <Hash value={version.fingerprint} />
                                        </span>
                                    </span>
                                </Link>
                            </li>
                        );
                    })}
                </ol>
            )}
        </Layout>
    );
}
