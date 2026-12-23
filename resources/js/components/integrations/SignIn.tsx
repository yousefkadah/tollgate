import { router } from '@inertiajs/react';
import { type FormEvent, useEffect, useState } from 'react';

import { send, words } from '../api';
import { copyText } from '../copy';
import DraftNote from '../helper/DraftNote';
import { Icon } from '../icons';
import { Field, Step } from './fields';
import { type IntegrationRow, services } from './services';

interface Next {
    url: string;
    /** Given where the person allows a code instead of being sent back. */
    code?: string;
    every?: number;
}

/** Starts a sign-in, and takes the person there unless they get a code to allow. */
export async function signIn(
    organization: number,
    provider: string,
    given: {
        url?: string;
        client_id?: string;
        /** The connection it renews, where it isn't a new one. */
        integration_id?: number;
    } = {},
): Promise<Next> {
    const next = (await send('POST', '/integrations/sign-in', 'Tollgate could not start this. Try again.', {
        organization_id: organization,
        provider,
        ...given,
    })) as unknown as Next;
    if (!next.code) window.location.assign(next.url);
    return next;
}

function Copied({ label, value }: { label: string; value: string }) {
    const [copied, setCopied] = useState(false);
    const copy = async () => {
        setCopied(await copyText(value));
        setTimeout(() => setCopied(false), 2000);
    };
    return (
        <li className="flex items-center gap-3 px-3 py-2">
            <span className="min-w-0 flex-1">
                <span className="block text-xs text-muted">{label}</span>
                <span className="block font-mono text-sm break-all">{value}</span>
            </span>
            <button
                type="button"
                onClick={() => void copy()}
                className="shrink-0 rounded-md border border-rule px-2.5 py-1 text-xs hover:bg-paper"
            >
                {copied ? 'Copied' : 'Copy'}
                <span className="sr-only"> {label}</span>
            </button>
        </li>
    );
}

/** The code to allow there, watched until it is. */
function Allow({ name, next, again }: { name: string; next: Next; again: () => void }) {
    const [error, setError] = useState<string | null>(null);
    useEffect(() => {
        if (error) return;
        const ask = async () => {
            try {
                const answer = await send('PUT', '/integrations/sign-in', `${name} could not be asked.`, {});
                if (answer.connected) router.visit('/integrations');
            } catch (problem) {
                setError(words(problem));
            }
        };
        const timer = setInterval(() => void ask(), (next.every ?? 5) * 1000);
        return () => clearInterval(timer);
    }, [error, name, next.every]);
    return (
        <div className="flex-1 space-y-5 p-5 text-center">
            <p className="text-sm text-muted">Check that {name} shows this code, and allow it there.</p>
            <p className="rounded-xl border border-rule bg-white py-5 font-mono text-3xl font-semibold tracking-widest">
                {next.code}
            </p>
            <a
                href={next.url}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-2 rounded-lg bg-sign px-6 py-2.5 font-medium text-white hover:bg-sign-deep"
            >
                Open {name}
                <Icon name="arrow" className="size-4" />
            </a>
            {error ? (
                <div role="alert" className="space-y-2">
                    <p className="text-sm text-stop">{error}</p>
                    <button type="button" onClick={again} className="text-sm text-sign hover:underline">
                        Start again
                    </button>
                </div>
            ) : (
                <p role="status" className="flex items-center justify-center gap-2 text-sm text-muted">
                    <span className="size-2 animate-pulse rounded-full bg-live motion-reduce:animate-none" />
                    Waiting for you to allow it. This page notices.
                </p>
            )}
        </div>
    );
}

/** Goes to the service, where the person allows Tollgate. There is no token to copy. */
export default function SignIn({
    provider,
    organization,
    renews,
    settings,
    registered,
    drafted,
    byToken,
}: {
    provider: string;
    organization: number;
    /** The connection it renews. */
    renews: number | undefined;
    settings: Partial<IntegrationRow['settings']>;
    /** Whether Tollgate has an app at the service's own cloud. */
    registered: boolean;
    drafted: boolean;
    byToken: () => void;
}) {
    const service = services[provider];
    const { app, address: asks, name } = service;
    const [address, setAddress] = useState(settings.url ?? '');
    const [clientId, setClientId] = useState(settings.client_id ?? '');
    const [next, setNext] = useState<Next | null>(null);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    if (!app) return null;

    const everyone = asks?.everyone ?? false;
    // Tollgate's app at a service's cloud is unknown to a server of someone's own.
    const needsApp = !registered || (!everyone && address.trim() !== '');
    const go = async (event: FormEvent) => {
        event.preventDefault();
        setBusy(true);
        setError(null);
        try {
            const started = await signIn(organization, provider, {
                url: address.trim() || undefined,
                client_id: needsApp ? clientId.trim() : undefined,
                integration_id: renews,
            });
            if (started.code) setNext(started);
        } catch (problem) {
            setError(words(problem));
        }
        // The page stays as it was for someone who comes back with the browser's button.
        setBusy(false);
    };
    if (next) return <Allow name={name} next={next} again={() => setNext(null)} />;

    const place = asks && (
        <Field
            name="url"
            label={asks.label}
            placeholder={asks.placeholder}
            value={address}
            onChange={(event) => setAddress(event.target.value)}
            inputMode="url"
            autoComplete="off"
            required={everyone}
        />
    );
    const first = everyone ? 2 : 1;
    return (
        <form onSubmit={(event) => void go(event)} className="flex flex-1 flex-col">
            <div className="flex-1 space-y-6 p-5">
                {drafted && <DraftNote next={`Check it, then press Continue on ${name}.`} />}
                <ol className="space-y-6">
                    {everyone && (
                        <Step number={1} title="Where is it?">
                            {place}
                        </Step>
                    )}
                    {needsApp && (
                        <>
                            <Step number={first} title={`Tell ${name} about your Tollgate, once`}>
                                <p className="text-sm text-muted">{app.how}</p>
                                <a
                                    href={app.at(address)}
                                    target="_blank"
                                    rel="noreferrer"
                                    className="inline-flex items-center gap-2 rounded-lg border border-rule bg-white px-4 py-2 text-sm font-medium shadow-sm hover:border-sign hover:text-sign"
                                >
                                    {app.label}
                                    <Icon name="arrow" className="size-4" />
                                </a>
                                <ul className="divide-y divide-rule rounded-xl border border-rule bg-white">
                                    <Copied label="Name" value="Tollgate" />
                                    {!app.code && (
                                        <Copied
                                            label="Address to come back to"
                                            value={`${window.location.origin}/integrations/callback`}
                                        />
                                    )}
                                    <Copied label="Permissions" value={app.permissions} />
                                </ul>
                            </Step>
                            <Step number={first + 1} title={`Paste the ${app.id} it shows`}>
                                <Field
                                    name="client_id"
                                    label={app.id}
                                    value={clientId}
                                    onChange={(event) => setClientId(event.target.value)}
                                    autoComplete="off"
                                    spellCheck={false}
                                    required
                                    hint="A public ID, not a key. It lets nobody in by itself."
                                />
                            </Step>
                        </>
                    )}
                    <Step
                        number={first + (needsApp ? 2 : 0)}
                        title={app.code ? `Allow Tollgate on ${name}` : `Allow Tollgate on ${name}, and come back`}
                    >
                        <p className="text-sm text-muted">
                            {name} asks you to log in and say yes. There is no token to copy, and you can take it back
                            there at any time.
                        </p>
                        {error && (
                            <p role="alert" className="text-sm text-stop">
                                {error}
                            </p>
                        )}
                    </Step>
                </ol>
                {asks && !everyone && (
                    <details open={address !== ''} className="rounded-xl border border-rule bg-white p-4">
                        <summary className="cursor-pointer text-sm font-medium">You run your own server</summary>
                        <div className="mt-4">{place}</div>
                    </details>
                )}
            </div>
            <footer className="sticky bottom-0 flex flex-wrap items-center gap-x-5 gap-y-3 border-t border-rule bg-white p-5">
                <button
                    type="submit"
                    disabled={busy}
                    className="inline-flex items-center gap-2 rounded-lg bg-sign px-6 py-2.5 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                >
                    {busy ? `Opening ${name}…` : `Continue on ${name}`}
                    {!busy && <Icon name="arrow" className="size-4" />}
                </button>
                <button type="button" onClick={byToken} className="text-sm text-muted hover:text-sign hover:underline">
                    Use a token instead
                </button>
            </footer>
        </form>
    );
}
