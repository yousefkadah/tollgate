import { Link } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useId, useState } from 'react';

import { send, words } from '../api';
import { Icon } from '../icons';
import { leaving } from '../leaving';
import { Logo } from '../logos';
import { type GithubSetup, https } from './services';

const GITHUB = 'https://github.com';

/** Takes the person to GitHub, with everything the app needs filled in there. */
async function allow(organization: number, given: { owner?: string; server?: string }) {
    const answer = await send(
        'POST',
        `/organizations/${organization}/github-app`,
        'Tollgate could not start this. Try again.',
        given,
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
    await leaving(() => form.submit());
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

const field = 'w-full rounded-lg px-1 py-2 font-mono text-sm';

/** Links to the page of a GitHub that shows whose account this browser is logged in with. */
export function Profile({ at, children }: { at: string | null; children: ReactNode }) {
    if (!at) return children;
    return (
        <a href={`${at}/settings/profile`} target="_blank" rel="noreferrer" className="text-sign hover:underline">
            {children}
        </a>
    );
}

/** Presses that take the person to GitHub, for their own account or an organization's. */
export function Connect({
    organization,
    label,
    at,
    note,
}: {
    organization: number;
    label: string;
    /** Their own GitHub server, where that is known. */
    at?: string | null;
    /** What to look at first, given the address of their GitHub once that is known. */
    note?: (there: string | null) => ReactNode;
}) {
    const id = useId();
    const [team, setTeam] = useState(false);
    const [owner, setOwner] = useState('');
    const [own, setOwn] = useState(Boolean(at));
    const [server, setServer] = useState(at ?? '');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const there = own ? https(server) : GITHUB;
    const go = async (event: FormEvent) => {
        event.preventDefault();
        setBusy(true);
        setError(null);
        try {
            await allow(organization, {
                owner: team ? owner.trim() : undefined,
                server: own ? server.trim() : undefined,
            });
        } catch (problem) {
            setError(words(problem));
        }
        // The page stays as it was for someone who comes back with the browser's button.
        setBusy(false);
    };
    return (
        <form onSubmit={go} className="min-w-0">
            {note?.(there)}
            {own && (
                <div className="mb-3 max-w-md">
                    <label htmlFor={`${id}-server`} className="mb-1 block text-sm">
                        Your GitHub’s address
                    </label>
                    <div className="flex items-center rounded-lg border border-rule bg-white px-2 focus-within:border-sign">
                        <input
                            id={`${id}-server`}
                            value={server}
                            onChange={(event) => setServer(event.target.value)}
                            required
                            inputMode="url"
                            autoCapitalize="none"
                            autoComplete="off"
                            spellCheck={false}
                            placeholder="https://github.example.com"
                            className={field}
                        />
                    </div>
                    <p className="mt-1 text-xs text-muted">The one you open it at. It may also end in ghe.com.</p>
                </div>
            )}
            {team && (
                <div className="mb-3 max-w-md">
                    <label htmlFor={`${id}-owner`} className="mb-1 block text-sm">
                        The organization’s name on GitHub
                    </label>
                    <div className="flex items-center rounded-lg border border-rule bg-white pr-2 focus-within:border-sign">
                        {/* Nobody typed the server's address yet: then only the name's own field. */}
                        <span className={there ? 'max-w-[60%] truncate pl-3 text-sm text-muted' : 'pl-2'}>
                            {there && `${there.replace('https://', '')}/`}
                        </span>
                        <input
                            id={`${id}-owner`}
                            value={owner}
                            onChange={(event) => setOwner(event.target.value)}
                            required
                            maxLength={39}
                            autoCapitalize="none"
                            autoComplete="off"
                            spellCheck={false}
                            placeholder="acme"
                            className={field}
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
                <button
                    type="button"
                    onClick={() => {
                        setOwn(!own);
                        setError(null);
                    }}
                    className="text-sm text-sign hover:underline"
                >
                    {own ? 'Use github.com' : 'We have our own GitHub server'}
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

/** The way to connect GitHub, by allowing it there. */
export default function GitHubCard({
    organization,
    setup,
    at,
    byHand,
}: {
    organization: number;
    /** The app that is made, but on no repository yet. */
    setup: GithubSetup | undefined;
    /** The server the setup helper filled in. */
    at?: string;
    /** Opens the form for a token. */
    byHand: () => void;
}) {
    const madeAt = setup && new URL(setup.install_url).origin;
    const manual = (
        <button type="button" onClick={byHand} className="text-sm text-muted hover:text-sign hover:underline">
            Use a token instead
        </button>
    );
    return (
        <section aria-label="GitHub" className="rounded-2xl border border-rule bg-white p-5 shadow-sm sm:p-6">
            <div className="flex flex-wrap items-center gap-4">
                <Logo service="github" name="GitHub" size="size-14" />
                <div className="min-w-0 flex-1 basis-56">
                    <h3 className="text-lg font-semibold">{setup ? 'One more step on GitHub' : 'Connect GitHub'}</h3>
                    <p className="mt-0.5 text-sm text-muted">
                        {setup
                            ? 'The app is made. Choose which repositories Tollgate may use.'
                            : 'Allow it on GitHub and choose your repositories. There is no token to copy.'}
                    </p>
                </div>
            </div>
            <div className="mt-5">
                <Way at={setup ? 1 : 0} />
            </div>
            {setup ? (
                <div className="mt-5 space-y-5">
                    <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
                        <a href={setup.install_url} className={primary}>
                            Choose repositories
                            <Icon name="arrow" className="size-4" />
                        </a>
                        <Link
                            href={`/organizations/${organization}/github-installation`}
                            className="text-sm text-sign hover:underline"
                        >
                            I already chose them
                        </Link>
                        <span className="ml-auto">{manual}</span>
                    </div>
                    <details className="text-sm">
                        <summary className="cursor-pointer text-muted">Something went wrong? Start again</summary>
                        <div className="mt-3">
                            <Connect
                                organization={organization}
                                label="Make a new app"
                                at={madeAt === GITHUB ? null : madeAt}
                            />
                        </div>
                    </details>
                </div>
            ) : (
                <>
                    <div className="mt-5 flex flex-wrap items-end justify-between gap-x-5 gap-y-3">
                        <Connect
                            organization={organization}
                            label="Connect GitHub"
                            at={at}
                            note={(there) => (
                                <p className="mb-4 text-sm text-muted">
                                    First check that this browser is <Profile at={there}>logged in to GitHub</Profile>{' '}
                                    with the account that has your repositories. GitHub may ask for your password.
                                </p>
                            )}
                        />
                        {manual}
                    </div>
                    <Facts>
                        <Fact>It reaches only the repositories you choose.</Fact>
                        <Fact>It opens draft pull requests, and never merges.</Fact>
                        <Fact>You can take it back on GitHub at any time.</Fact>
                    </Facts>
                </>
            )}
        </section>
    );
}
