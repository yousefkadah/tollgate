import { Form, Link } from '@inertiajs/react';
import { useState } from 'react';

import { Hash } from '../Layout';
import { Icon, type IconName } from '../icons';
import { Logo } from '../logos';
import { type Account, called, codeHostNames } from '../integrations/accounts';
import type { PolicyRepository } from '../../types';

const steps: { icon: IconName; label: string; note: string }[] = [
    { icon: 'merged', label: 'Merged on the branch', note: 'Pull requests are never read' },
    { icon: 'commit', label: 'Drafted', note: 'A draft changes nothing' },
    { icon: 'people', label: 'Proposed by an admin', note: 'After reading what it changes' },
    { icon: 'check', label: 'Approved by a second admin', note: 'Only then is it in force' },
];

/**
 * How a commit becomes rules in force: the repository drafts, and people decide in the console.
 * `at` is the step a draft has reached; without it, the steps explain the path.
 */
export function PolicyFlow({
    at,
    stopped = false,
    alone = false,
}: {
    at?: number;
    stopped?: boolean;
    /** Whether one person is the whole organization, and so approves their own rules. */
    alone?: boolean;
}) {
    return (
        <ol className="grid gap-2 sm:grid-cols-4" aria-label="From a commit to rules in force">
            {steps.map((step, index) => {
                const done = at !== undefined && index < at;
                const current = at !== undefined && index === at && !stopped;
                const mark = done
                    ? 'bg-sign text-white'
                    : current
                      ? 'border-2 border-amber bg-white text-ink'
                      : at === undefined
                        ? 'bg-tint text-sign'
                        : 'bg-paper text-muted';
                return (
                    <li key={step.label} className="relative flex items-start gap-3 sm:flex-col sm:gap-2">
                        {index < steps.length - 1 && (
                            <span
                                className={`absolute top-4 left-4 hidden h-0.5 w-full sm:block ${done ? 'bg-sign' : 'bg-rule'}`}
                                aria-hidden="true"
                            />
                        )}
                        <span
                            className={`relative z-10 flex size-8 shrink-0 items-center justify-center rounded-full ${mark}`}
                            aria-hidden="true"
                        >
                            <Icon name={done ? 'check' : step.icon} className="size-4" />
                            {current && (
                                <span className="absolute inset-0 animate-ping rounded-full border-2 border-amber opacity-40" />
                            )}
                        </span>
                        <span className="min-w-0 sm:pr-3">
                            <span className={`block text-sm font-medium ${done || current ? '' : 'text-muted'}`}>
                                {alone && index === steps.length - 1 ? 'Approved by you' : step.label}
                                {done && <span className="sr-only"> (done)</span>}
                                {current && <span className="sr-only"> (waiting)</span>}
                            </span>
                            <span className="block text-xs text-muted">{step.note}</span>
                        </span>
                    </li>
                );
            })}
        </ol>
    );
}

interface Waiting {
    id: number;
    rule_set: string;
    path: string;
    source_commit: string;
    created_at: string;
}

export interface PolicyEntry {
    organization: { id: number; name: string };
    repository: PolicyRepository | null;
    drafts: Waiting[];
    canManage: boolean;
    /** Whether one person is the whole organization, and so approves their own rules. */
    alone: boolean;
    /** The accounts on code hosts it can be read with. */
    accounts: Account[];
}

const when = (at: string) => new Date(at).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });

/** One organization's policy repository: where it is, what the last check found, and the drafts waiting. */
export function PolicyRepositoryPanel({ entry, named }: { entry: PolicyEntry; named: boolean }) {
    const { organization, repository, drafts, canManage } = entry;
    const base = `/organizations/${organization.id}/policy-repository`;

    if (!repository) {
        return (
            <div className="rounded-xl border border-dashed border-rule bg-white p-5">
                <p className="flex items-center gap-2 font-medium">
                    <Icon name="branch" className="size-4 text-sign" />
                    {named ? `${organization.name}: no policy repository` : 'No policy repository'}
                </p>
                <p className="mt-1 max-w-2xl text-sm text-muted">
                    Rules are written here in the console. Teams that keep policy in Git can link a repository with one
                    file per rule set: Tollgate drafts a version from each merged change, and{' '}
                    {entry.alone ? 'you' : 'two admins'} still decide here. Download any version as its file to start
                    the repository from.
                </p>
                {canManage && <LinkForm entry={entry} />}
            </div>
        );
    }

    return (
        <div className="rounded-xl border border-rule bg-white p-5 shadow-sm">
            <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="flex min-w-0 items-center gap-3">
                    <Logo service={repository.code_host} name={codeHostNames[repository.code_host]} size="size-10" />
                    <div className="min-w-0">
                        {named && <p className="text-xs text-muted">{organization.name}</p>}
                        <p className="truncate font-mono text-base font-medium">{repository.repo}</p>
                        <p className="mt-1 flex flex-wrap gap-2 text-xs">
                            <span className="flex items-center gap-1 rounded-full bg-tint px-2 py-0.5 text-sign-deep">
                                <Icon name="branch" className="size-3" />
                                {repository.branch}
                            </span>
                            <span className="flex items-center gap-1 rounded-full bg-paper px-2 py-0.5 text-muted">
                                <Icon name="folder" className="size-3" />
                                {repository.directory === '' ? 'the root' : `${repository.directory}/`}
                            </span>
                        </p>
                    </div>
                </div>
                {canManage && (
                    <Form action={`${base}/checks`} method="post">
                        {({ processing }) => (
                            <button
                                type="submit"
                                disabled={processing}
                                className="flex items-center gap-1.5 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm text-sign hover:border-sign disabled:opacity-60"
                            >
                                <Icon name="reverted" className="size-3.5" />
                                {processing ? 'Checking…' : 'Check now'}
                            </button>
                        )}
                    </Form>
                )}
            </div>

            <div className="mt-4 flex flex-wrap items-center gap-x-5 gap-y-1 text-xs text-muted">
                {repository.last_commit ? (
                    <span className="flex items-center gap-1.5">
                        <Icon name="commit" className="size-3.5" />
                        Last read at <Hash value={repository.last_commit} />
                    </span>
                ) : (
                    <span>Not read yet</span>
                )}
                {repository.checked_at && (
                    <span className="flex items-center gap-1.5">
                        <Icon name="clock" className="size-3.5" />
                        Checked {when(repository.checked_at)}, then every five minutes
                    </span>
                )}
            </div>

            {repository.error && (
                <p className="mt-3 flex items-start gap-2 rounded-lg border border-stop/40 bg-stop/10 px-3 py-2 text-sm text-stop">
                    <Icon name="warning" className="mt-0.5" />
                    <span>
                        The last check couldn't read the repository:{' '}
                        <span className="break-words">{repository.error}</span>
                    </span>
                </p>
            )}

            <div className="mt-5 grid gap-4 lg:grid-cols-2">
                <div className="min-w-0">
                    <h3 className="flex items-center gap-2 text-sm font-medium">
                        <span className="flex size-5 items-center justify-center rounded-full bg-amber text-xs text-ink">
                            {drafts.length}
                        </span>
                        Drafts waiting to be proposed
                    </h3>
                    {drafts.length === 0 ? (
                        <p className="mt-2 text-sm text-muted">
                            Nothing waiting. The repository matches what was proposed.
                        </p>
                    ) : (
                        <ul className="mt-2 space-y-2">
                            {drafts.map((draft) => (
                                <li key={draft.id}>
                                    <Link
                                        href={`/rule-drafts/${draft.id}`}
                                        className="flex items-center justify-between gap-3 rounded-lg border border-amber/60 px-3 py-2 hover:bg-paper/40"
                                    >
                                        <span className="min-w-0">
                                            <span className="block truncate font-medium text-sign">
                                                {draft.rule_set}
                                            </span>
                                            <span className="block truncate font-mono text-xs text-muted">
                                                {draft.path} at <Hash value={draft.source_commit} length={7} />
                                            </span>
                                        </span>
                                        <span className="flex shrink-0 items-center gap-1 text-xs text-sign">
                                            Review <Icon name="arrow" className="size-3.5" />
                                        </span>
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    )}
                </div>
                <div className="min-w-0">
                    <h3 className="flex items-center gap-2 text-sm font-medium">
                        <span
                            className={`flex size-5 items-center justify-center rounded-full text-xs ${
                                repository.problems.length > 0 ? 'bg-stop text-white' : 'bg-sign text-white'
                            }`}
                        >
                            {repository.problems.length}
                        </span>
                        Files that drafted nothing
                    </h3>
                    {repository.problems.length === 0 ? (
                        <p className="mt-2 text-sm text-muted">Every rule file at the last commit read cleanly.</p>
                    ) : (
                        <ul className="mt-2 space-y-2">
                            {repository.problems.map((problem) => (
                                <li key={problem.path} className="rounded-lg border border-stop/30 bg-stop/5 px-3 py-2">
                                    <span className="block font-mono text-xs font-medium break-all">
                                        {problem.path}
                                    </span>
                                    <span className="mt-0.5 block text-xs break-words text-muted">
                                        {problem.reason}
                                    </span>
                                </li>
                            ))}
                        </ul>
                    )}
                </div>
            </div>

            {canManage && (
                <details className="mt-5 border-t border-rule pt-4 text-sm">
                    <summary className="cursor-pointer text-muted hover:text-ink">
                        Change or unlink the repository
                    </summary>
                    <LinkForm entry={entry} />
                    <Form action={base} method="delete" className="mt-3">
                        {({ processing }) => (
                            <button
                                type="submit"
                                disabled={processing}
                                className="flex items-center gap-1.5 rounded-lg border border-stop/40 px-3 py-1.5 text-sm text-stop hover:bg-stop/10 disabled:opacity-60"
                            >
                                <Icon name="trash" className="size-3.5" />
                                Unlink. Drafts and proposed versions stay.
                            </button>
                        )}
                    </Form>
                </details>
            )}
        </div>
    );
}

function LinkForm({ entry }: { entry: PolicyEntry }) {
    const { organization, repository, accounts } = entry;
    const [chosen, setChosen] = useState(
        accounts.find((account) => account.id === repository?.integration_id) ?? accounts[0],
    );
    if (!chosen) {
        return (
            <p className="mt-3 text-sm">
                <Link href="/integrations" className="text-sign hover:underline">
                    Connect a code host
                </Link>{' '}
                first. Tollgate reads the repository with that integration.
            </p>
        );
    }
    const field =
        'mt-1 w-full rounded-lg border border-rule bg-white px-3 py-2 text-sm focus:border-sign focus:outline-none';
    return (
        <Form action={`/organizations/${organization.id}/policy-repository`} method="post" className="mt-4">
            {({ errors, processing }) => (
                <>
                    <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                        <label className="text-sm">
                            Code host
                            <select
                                name="integration_id"
                                value={chosen.id}
                                onChange={(event) =>
                                    setChosen(accounts.find(({ id }) => id === Number(event.target.value)) ?? chosen)
                                }
                                className={field}
                            >
                                {accounts.map((account) => (
                                    <option key={account.id} value={account.id}>
                                        {called(account, accounts)}
                                    </option>
                                ))}
                            </select>
                            <input type="hidden" name="code_host" value={chosen.host} />
                            {errors.code_host && (
                                <span className="mt-1 block text-xs text-stop">{errors.code_host}</span>
                            )}
                        </label>
                        <label className="text-sm">
                            Repository
                            <input
                                name="repo"
                                defaultValue={repository?.repo ?? ''}
                                placeholder="acme/policy"
                                required
                                className={`${field} font-mono`}
                            />
                            {errors.repo && <span className="mt-1 block text-xs text-stop">{errors.repo}</span>}
                        </label>
                        <label className="text-sm">
                            Branch
                            <input
                                name="branch"
                                defaultValue={repository?.branch ?? 'main'}
                                required
                                className={`${field} font-mono`}
                            />
                            {errors.branch && <span className="mt-1 block text-xs text-stop">{errors.branch}</span>}
                        </label>
                        <label className="text-sm">
                            Folder
                            <input
                                name="directory"
                                defaultValue={repository?.directory ?? 'tollgate'}
                                placeholder="the root"
                                className={`${field} font-mono`}
                            />
                            {errors.directory && (
                                <span className="mt-1 block text-xs text-stop">{errors.directory}</span>
                            )}
                        </label>
                    </div>
                    <button
                        type="submit"
                        disabled={processing}
                        className="mt-3 flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                    >
                        <Icon name="branch" className="size-4" />
                        {repository ? 'Save and read it' : 'Link and read it'}
                    </button>
                </>
            )}
        </Form>
    );
}
