import { Form, Link } from '@inertiajs/react';

import Layout from '../../components/Layout';
import { Icon } from '../../components/icons';
import { Dot, StatTile } from '../../components/overview';
import { type PolicyEntry, PolicyFlow, PolicyRepositoryPanel } from '../../components/rules/policy';
import { PackStops } from '../../components/rules/WouldStop';
import { RulesSummary } from '../../components/rules/summary';
import { ProjectMark } from '../../components/projects/Mark';
import { about, useChoice } from '../../components/projects/choice';
import type { Organization, RuleLevel, RulePack, RuleSet } from '../../types';

interface Standing {
    active: number | null;
    pending: number;
    shadow: number;
    drafts: number;
}

/** Each level sits a step further in, from a medium screen up, as it narrows what the one above allows. */
const indents = ['', 'md:ml-5', 'md:ml-10'];

const levels: { key: RuleLevel; label: string; note: string }[] = [
    { key: 'org', label: 'Organization', note: 'Apply to every run' },
    { key: 'team', label: 'Team', note: "Add to the organization's rules for a team's projects" },
    { key: 'repo', label: 'Repository', note: 'Add to both for one repository' },
];

export default function Index({
    ruleSets,
    hiddenRuleSets,
    standing,
    packs,
    organizations,
    policyRepositories,
}: {
    ruleSets: RuleSet[];
    /** How many hold only for projects other than the chosen one. */
    hiddenRuleSets: number;
    standing: Record<number, Standing>;
    packs: RulePack[];
    organizations: Organization[];
    policyRepositories: PolicyEntry[];
}) {
    const { project: narrowed } = useChoice();
    const alone = policyRepositories.length > 0 && policyRepositories.every((entry) => entry.alone);
    const of = (set: RuleSet): Standing => standing[set.id] ?? { active: null, pending: 0, shadow: 0, drafts: 0 };
    const total = (key: 'pending' | 'shadow') => ruleSets.reduce((sum, set) => sum + of(set)[key], 0);
    const inForce = ruleSets.filter((set) => of(set).active !== null).length;

    return (
        <Layout title="Rules">
            <h1 className="mb-2 text-2xl font-semibold">Rules</h1>
            <p className="mb-6 max-w-2xl text-sm text-muted">
                Each level can only add restrictions: organization rules apply everywhere, then team rules, then
                repository rules. Every version is immutable and takes effect once{' '}
                {alone ? 'you approve' : 'a second admin approves'} it.
            </p>

            <div className="mb-8 grid gap-3 sm:grid-cols-3">
                <StatTile
                    icon="check"
                    color="bg-sign"
                    label="In force"
                    value={`${inForce} of ${ruleSets.length}`}
                    note="Rule sets with an approved version"
                />
                <StatTile
                    icon="waiting"
                    color="bg-amber"
                    label={alone ? 'Waiting for you' : 'Waiting for a second admin'}
                    value={total('pending')}
                    note="Proposed versions not in force yet"
                />
                <StatTile
                    icon="shadow"
                    color="bg-muted"
                    label="In shadow"
                    value={total('shadow')}
                    note="Checked on every run and reported, not enforced"
                />
            </div>

            {ruleSets.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    No rule sets yet.
                </p>
            ) : (
                <ol className="space-y-3">
                    {levels.map((level, index) => {
                        const sets = ruleSets.filter((set) => set.level === level.key);
                        return (
                            <li
                                key={level.key}
                                className={`grid gap-3 rounded-xl border border-rule bg-white p-4 shadow-sm md:grid-cols-[12rem_1fr] ${indents[index]}`}
                            >
                                <div>
                                    <p className="flex items-center gap-2 font-medium">
                                        <span className="flex size-6 items-center justify-center rounded-full bg-tint text-xs font-semibold text-sign">
                                            {index + 1}
                                        </span>
                                        {level.label}
                                    </p>
                                    <p className="mt-1 text-xs text-muted">{level.note}</p>
                                </div>
                                {sets.length === 0 ? (
                                    <p className="self-center text-sm text-muted">None at this level.</p>
                                ) : (
                                    <ul className="grid gap-2 sm:grid-cols-2">
                                        {sets.map((set) => {
                                            const state = of(set);
                                            return (
                                                <li key={set.id}>
                                                    <Link
                                                        href={`/rule-sets/${set.id}`}
                                                        className="block h-full rounded-lg border border-rule px-3 py-2.5 hover:border-sign hover:bg-paper/40"
                                                    >
                                                        <span className="flex items-center justify-between gap-2">
                                                            <span className="flex min-w-0 items-center gap-2 font-medium text-sign">
                                                                {set.project_id !== null && (
                                                                    <ProjectMark id={set.project_id} />
                                                                )}
                                                                <span className="truncate">{set.name}</span>
                                                            </span>
                                                            {set.team && (
                                                                <span className="text-xs text-muted">{set.team}</span>
                                                            )}
                                                        </span>
                                                        <span className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
                                                            {state.active !== null ? (
                                                                <span className="flex items-center gap-1.5 text-sign-deep">
                                                                    <Dot color="bg-sign" size="size-2" />v{state.active}{' '}
                                                                    in force
                                                                </span>
                                                            ) : (
                                                                <span className="flex items-center gap-1.5 text-muted">
                                                                    <Dot color="bg-rule" size="size-2" />
                                                                    Nothing in force
                                                                </span>
                                                            )}
                                                            {state.pending > 0 && (
                                                                <span className="flex items-center gap-1.5">
                                                                    <Dot color="bg-amber" pulse size="size-2" />
                                                                    {state.pending} waiting for approval
                                                                </span>
                                                            )}
                                                            {state.shadow > 0 && (
                                                                <span className="text-muted">
                                                                    ◐ {state.shadow} in shadow
                                                                </span>
                                                            )}
                                                            {state.drafts > 0 && (
                                                                <span className="flex items-center gap-1 text-muted">
                                                                    <Icon name="branch" className="size-3" />
                                                                    {state.drafts === 1
                                                                        ? 'a draft from the repository'
                                                                        : `${state.drafts} drafts from the repository`}
                                                                </span>
                                                            )}
                                                        </span>
                                                    </Link>
                                                </li>
                                            );
                                        })}
                                    </ul>
                                )}
                            </li>
                        );
                    })}
                </ol>
            )}

            {hiddenRuleSets > 0 && narrowed && (
                <p className="mt-3 text-sm text-muted">
                    {hiddenRuleSets === 1 ? '1 more rule set doesn’t' : `${hiddenRuleSets} more rule sets don’t`} hold
                    for {narrowed.name}.{' '}
                    <Link href={about('/rule-sets', 'all')} className="text-sign underline-offset-2 hover:underline">
                        Show every rule set
                    </Link>
                </p>
            )}

            {policyRepositories.some((entry) => entry.repository || entry.canManage) && (
                <section className="mt-10" aria-labelledby="policy-repository">
                    <h2 id="policy-repository" className="mb-2 text-lg font-semibold">
                        Policy repository
                    </h2>
                    <p className="mb-4 max-w-2xl text-sm text-muted">
                        Keep rules in Git if your team prefers: each merged change to the branch drafts a version. A
                        draft never takes effect by itself, so whoever can push to the repository still can't change the
                        rules alone.
                    </p>
                    <div className="mb-4 rounded-xl border border-rule bg-white p-4">
                        <PolicyFlow alone={alone} />
                    </div>
                    <div className="space-y-4">
                        {policyRepositories
                            .filter((entry) => entry.repository || entry.canManage)
                            .map((entry) => (
                                <PolicyRepositoryPanel
                                    key={entry.organization.id}
                                    entry={entry}
                                    named={policyRepositories.length > 1}
                                />
                            ))}
                    </div>
                </section>
            )}

            <h2 className="mt-10 mb-2 text-lg font-semibold">Rule packs</h2>
            <p className="mb-4 max-w-2xl text-sm text-muted">
                Ready-made organization rules for a kind of work. Adding one proposes it as a rule set of its own: it
                only adds restrictions, and takes effect when {alone ? 'you approve' : 'a second admin approves'} it.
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
                        {pack.stops.map(({ organization, projects }) => (
                            <PackStops
                                key={organization}
                                projects={projects}
                                limit={pack.rules.data_class ?? ''}
                                where={
                                    organizations.length > 1
                                        ? (organizations.find(({ id }) => id === organization)?.name ?? null)
                                        : null
                                }
                            />
                        ))}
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
