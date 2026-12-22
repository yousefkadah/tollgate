import { Link, router } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { send, words } from '../api';
import { Icon } from '../icons';
import { Logo } from '../logos';
import Disconnect from './Disconnect';
import type { GithubSetup, IntegrationRow } from './services';

/** Takes the person to GitHub, with everything the app needs filled in there. */
async function allow(organization: number, owner: string) {
    const answer = await send(
        'POST',
        `/organizations/${organization}/github-app`,
        'Tollgate could not start this. Try again.',
        owner ? { owner } : {},
    );
    // GitHub takes the app's description only as a form a browser posts.
    const form = document.createElement('form');
    form.method = 'post';
    form.action = String(answer.url);
    const manifest = document.createElement('input');
    manifest.type = 'hidden';
    manifest.name = 'manifest';
    manifest.value = String(answer.manifest);
    form.append(manifest);
    document.body.append(form);
    form.submit();
    form.remove();
}

const steps = [
    { title: 'Create the app', note: 'On GitHub, press Create GitHub App. Everything is filled in.' },
    { title: 'Choose repositories', note: 'Pick the ones Tollgate may use, and press Install.' },
    { title: 'Done', note: 'GitHub brings you back here, connected.' },
];

/** The way there: what is done, and what comes next. */
function Way({ at }: { at: number }) {
    return (
        <ol className="grid gap-3 sm:grid-cols-3">
            {steps.map((step, index) => {
                const done = index < at;
                const current = index === at;
                return (
                    <li
                        key={step.title}
                        aria-current={current ? 'step' : undefined}
                        className={`flex gap-3 rounded-xl border p-3 ${
                            current ? 'border-live bg-tint/60' : 'border-rule bg-white'
                        }`}
                    >
                        <span
                            className={`grid size-7 shrink-0 place-items-center rounded-full text-xs font-semibold ${
                                done || current ? 'bg-sign text-white' : 'bg-tint text-sign'
                            }`}
                        >
                            {done ? <Icon name="check" className="size-4" /> : index + 1}
                        </span>
                        <span className="min-w-0">
                            <span className="block text-sm font-medium">
                                {step.title}
                                {done && <span className="sr-only"> (done)</span>}
                            </span>
                            <span className="mt-0.5 block text-xs text-muted">{step.note}</span>
                        </span>
                    </li>
                );
            })}
        </ol>
    );
}

const primary =
    'inline-flex items-center justify-center gap-2 rounded-lg bg-sign px-5 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60';

/** Presses that take the person to GitHub, for their own account or an organization's. */
function Connect({ organization, label }: { organization: number; label: string }) {
    const [team, setTeam] = useState(false);
    const [owner, setOwner] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const go = async (event: FormEvent) => {
        event.preventDefault();
        setBusy(true);
        setError(null);
        try {
            await allow(organization, team ? owner.trim() : '');
        } catch (problem) {
            setError(words(problem));
        }
        // The page stays as it was for someone who comes back with the browser's button.
        setBusy(false);
    };
    return (
        <form onSubmit={go}>
            {team && (
                <div className="mb-3 max-w-sm">
                    <label htmlFor="owner" className="mb-1 block text-sm">
                        The organization’s name on GitHub
                    </label>
                    <div className="flex items-center rounded-lg border border-rule bg-white focus-within:border-sign">
                        <span className="pl-3 text-sm text-muted">github.com/</span>
                        <input
                            id="owner"
                            value={owner}
                            onChange={(event) => setOwner(event.target.value)}
                            required
                            maxLength={39}
                            autoCapitalize="none"
                            autoComplete="off"
                            spellCheck={false}
                            placeholder="acme"
                            className="w-full rounded-lg px-1 py-2 font-mono text-sm"
                        />
                    </div>
                </div>
            )}
            <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
                <button type="submit" disabled={busy} className={primary}>
                    {busy ? 'Opening GitHub…' : label}
                    {!busy && <Icon name="arrow" className="size-4" />}
                </button>
                <button
                    type="button"
                    onClick={() => {
                        setTeam(!team);
                        setError(null);
                    }}
                    className="text-sm text-sign hover:underline"
                >
                    {team ? 'Use my own account' : 'My repositories belong to an organization'}
                </button>
            </div>
            {error && (
                <p role="alert" className="mt-3 text-sm text-stop">
                    {error}
                </p>
            )}
        </form>
    );
}

function Facts({ children }: { children: ReactNode }) {
    return <ul className="mt-5 grid gap-x-6 gap-y-2 text-xs text-muted sm:grid-cols-3">{children}</ul>;
}

function Fact({ children }: { children: ReactNode }) {
    return (
        <li className="flex gap-2">
            <Icon name="check" className="mt-0.5 size-3.5 shrink-0 text-sign" />
            <span>{children}</span>
        </li>
    );
}

/** GitHub, connected by allowing it there. */
export default function GitHubCard({
    organization,
    row,
    setup,
    addsProjects,
    byHand,
}: {
    organization: number;
    row: IntegrationRow | undefined;
    setup: GithubSetup | undefined;
    addsProjects: boolean;
    /** Opens the form for a token or a GitHub Enterprise server. */
    byHand: () => void;
}) {
    const working = row?.has_token ?? false;
    const account = row?.settings.account;
    const problem = working ? row?.settings.problem : null;
    const manual = (
        <button type="button" onClick={byHand} className="text-sm text-muted hover:text-sign hover:underline">
            {working && !account ? 'Change the token' : 'Use a token, or GitHub Enterprise'}
        </button>
    );
    return (
        <section
            aria-label="GitHub"
            className={`rounded-2xl border bg-white p-5 shadow-sm sm:p-6 ${
                working && !setup && !problem ? 'border-good ring-1 ring-good/50' : 'border-rule'
            }`}
        >
            <div className="flex flex-wrap items-center gap-4">
                <Logo service="github" name="GitHub" size="size-14" />
                <div className="min-w-0 flex-1 basis-56">
                    <h2 className="text-lg font-semibold">
                        {setup ? 'One more step on GitHub' : working ? 'GitHub is connected' : 'Connect GitHub'}
                    </h2>
                    <p className="mt-0.5 text-sm text-muted">
                        {setup
                            ? 'The app is made. Choose which repositories Tollgate may use.'
                            : account
                              ? `${account} · ${row?.settings.repositories === 'all' ? 'all repositories' : 'the repositories you chose'}`
                              : working
                                ? `With a token${row?.settings.url ? ` · ${row.settings.url}` : ''}`
                                : 'Allow it on GitHub and choose your repositories. There is no token to copy.'}
                    </p>
                </div>
                {working && !setup && (
                    <span
                        className={`flex items-center gap-1.5 rounded-full px-3 py-1 text-sm font-medium ${
                            problem ? 'bg-stop/10 text-stop' : 'bg-tint text-sign'
                        }`}
                    >
                        <Icon name={problem ? 'warning' : 'connected'} className="size-4" />
                        {problem ? 'Stopped' : 'Connected'}
                    </span>
                )}
            </div>
            {problem && !setup && (
                <p role="alert" className="mt-3 text-sm text-stop">
                    {problem}
                </p>
            )}

            {setup ? (
                <div className="mt-5 space-y-5">
                    <Way at={1} />
                    <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
                        <a href={`https://github.com/apps/${setup.slug}/installations/new`} className={primary}>
                            Choose repositories
                            <Icon name="arrow" className="size-4" />
                        </a>
                        <Link
                            href={`/organizations/${organization}/github-installation`}
                            className="text-sm text-sign hover:underline"
                        >
                            I already chose them
                        </Link>
                        <span className="ml-auto flex flex-wrap gap-x-5 gap-y-2">
                            {manual}
                            {row && <Disconnect row={row} name="GitHub" />}
                        </span>
                    </div>
                    <details className="text-sm">
                        <summary className="cursor-pointer text-muted">Something went wrong? Start again</summary>
                        <div className="mt-3">
                            <Connect organization={organization} label="Make a new app" />
                        </div>
                    </details>
                </div>
            ) : working ? (
                <div className="mt-5 flex flex-wrap items-center gap-x-5 gap-y-3">
                    {addsProjects && (
                        <Link href={`/organizations/${organization}/projects/create?host=github`} className={primary}>
                            <Icon name="plus" className="size-4" />
                            Add a project
                        </Link>
                    )}
                    {row?.settings.manage_url && (
                        <a
                            href={row.settings.manage_url}
                            className="rounded-lg border border-rule px-4 py-2 text-sm hover:bg-paper"
                        >
                            Change repositories
                        </a>
                    )}
                    {!account && !row?.settings.url && (
                        <details className="text-sm">
                            <summary className="cursor-pointer text-sign">Connect without a token</summary>
                            <div className="mt-3">
                                <Connect organization={organization} label="Connect GitHub" />
                            </div>
                        </details>
                    )}
                    {row && (
                        <button
                            type="button"
                            onClick={() => router.post(`/integrations/${row.id}/check`, {}, { preserveScroll: true })}
                            className="rounded-lg border border-rule px-4 py-2 text-sm hover:bg-paper"
                        >
                            Check<span className="sr-only"> GitHub</span>
                        </button>
                    )}
                    <span className="ml-auto flex flex-wrap gap-x-5 gap-y-2">
                        {manual}
                        {row && <Disconnect row={row} name="GitHub" />}
                    </span>
                </div>
            ) : (
                <div className="mt-5">
                    <Way at={0} />
                    <div className="mt-5 flex flex-wrap items-end justify-between gap-x-5 gap-y-3">
                        <Connect organization={organization} label="Connect GitHub" />
                        {manual}
                    </div>
                    <p className="mt-3 text-xs text-muted">
                        First check that this browser is{' '}
                        <a
                            href="https://github.com/settings/profile"
                            target="_blank"
                            rel="noreferrer"
                            className="text-sign hover:underline"
                        >
                            logged in to GitHub
                        </a>{' '}
                        with the account that has your repositories. GitHub may ask for your password.
                    </p>
                    <Facts>
                        <Fact>It reaches only the repositories you choose.</Fact>
                        <Fact>It opens draft pull requests, and never merges.</Fact>
                        <Fact>You can take it back on GitHub at any time.</Fact>
                    </Facts>
                </div>
            )}
        </section>
    );
}
