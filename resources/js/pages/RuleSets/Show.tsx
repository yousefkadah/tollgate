import { Link } from '@inertiajs/react';

import Layout, { Hash } from '../../components/Layout';
import { Icon, type IconName } from '../../components/icons';
import { Dot } from '../../components/overview';
import { ProjectLink } from '../../components/projects/Mark';
import { useChoice } from '../../components/projects/choice';
import type { RuleSet, RuleStatus, RuleVersion } from '../../types';

interface Props {
    ruleSet: RuleSet;
    versions: RuleVersion[];
    canPropose: boolean;
    policy: PolicyStanding | null;
    /** Whether one person is the whole organization, and so approves their own rules. */
    alone: boolean;
}

/** How the rule set stands against the policy repository's file at the last commit read. */
interface PolicyStanding {
    repo: string;
    branch: string;
    last_commit: string | null;
    /** Null when the repository has no file for this rule set. */
    matches: boolean | null;
    drafts: { id: number; path: string; source_commit: string; created_at: string }[];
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

export default function Show({ ruleSet, versions, canPropose, policy, alone }: Props) {
    const { find } = useChoice();
    const project = ruleSet.project_id === null ? undefined : find(ruleSet.project_id);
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
                    {project && (
                        <p className="mt-2">
                            <ProjectLink id={project.id} name={project.name} />
                        </p>
                    )}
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

            {policy && <PolicyBanner policy={policy} />}

            {versions.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    No versions yet. A proposed version takes effect once{' '}
                    {alone ? 'you approve' : 'a second admin approves'} it.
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
                                        <span className="text-sm font-medium">
                                            {alone && version.status === 'pending' ? 'Waiting for you' : status.label}
                                        </span>
                                    </span>
                                    <span className="mt-1 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
                                        <span>Proposed {day(version.created_at)}</span>
                                        {version.activated_at && (
                                            <span>
                                                {version.status === 'shadow' ? 'In shadow since' : 'Approved'}{' '}
                                                {day(version.activated_at)}
                                            </span>
                                        )}
                                        {version.self_approved && (
                                            <span className="rounded-full bg-amber/20 px-2 font-medium text-ink">
                                                Self-approved
                                            </span>
                                        )}
                                        <span>
                                            Fingerprint <Hash value={version.fingerprint} />
                                        </span>
                                        {version.policy_commit && (
                                            <span className="flex items-center gap-1">
                                                <Icon name="branch" className="size-3" />
                                                From the repository at <Hash value={version.policy_commit} length={7} />
                                            </span>
                                        )}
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

function PolicyBanner({ policy }: { policy: PolicyStanding }) {
    const look =
        policy.matches === true
            ? {
                  icon: 'check' as const,
                  frame: 'border-sign/40 bg-tint/40',
                  mark: 'bg-sign text-white',
                  text: 'The version in force says what the repository says.',
              }
            : policy.matches === false
              ? {
                    icon: 'warning' as const,
                    frame: 'border-amber/60 bg-amber/10',
                    mark: 'bg-amber text-ink',
                    text: "The version in force differs from the repository's file.",
                }
              : {
                    icon: 'branch' as const,
                    frame: 'border-rule bg-white',
                    mark: 'bg-paper text-muted',
                    text: 'The repository has no file for this rule set.',
                };
    return (
        <div className={`mb-6 rounded-xl border px-4 py-3 ${look.frame}`}>
            <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
                <span
                    className={`flex size-7 shrink-0 items-center justify-center rounded-full ${look.mark}`}
                    aria-hidden="true"
                >
                    <Icon name={look.icon} className="size-4" />
                </span>
                <span className="font-medium">{look.text}</span>
                <span className="text-xs text-muted">
                    <span className="font-mono">{policy.repo}</span> on {policy.branch}
                    {policy.last_commit && (
                        <>
                            {' '}
                            at <Hash value={policy.last_commit} length={7} />
                        </>
                    )}
                </span>
            </p>
            {policy.drafts.map((draft) => (
                <Link
                    key={draft.id}
                    href={`/rule-drafts/${draft.id}`}
                    className="mt-2 flex items-center justify-between gap-3 rounded-lg border border-amber/60 bg-white px-3 py-2 text-sm hover:bg-paper/40"
                >
                    <span className="flex min-w-0 items-center gap-2">
                        <Dot color="bg-amber" pulse size="size-2" />
                        <span className="truncate">
                            A draft from <span className="font-mono text-xs">{draft.path}</span> waits to be proposed
                        </span>
                    </span>
                    <span className="flex shrink-0 items-center gap-1 text-xs text-sign">
                        Review <Icon name="arrow" className="size-3.5" />
                    </span>
                </Link>
            ))}
        </div>
    );
}
