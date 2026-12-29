import { router } from '@inertiajs/react';
import { type FormEvent, useEffect, useState } from 'react';

import { send, words } from '../api';
import { copyText } from '../copy';
import DraftNote from '../helper/DraftNote';
import { draftSent } from '../helper/store';
import { Icon } from '../icons';
import { Field, Step } from './fields';
import { type IntegrationRow, type OnePress, services } from './services';
import { isOwnServer, pageOf, placeOf } from './ways';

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
        /** The organization at Sentry, or the workspace at Bitbucket. */
        organization?: string;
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
        let timer: ReturnType<typeof setTimeout> | undefined;
        let left = false;
        // One question at a time: the code works once, so a second one in between would fail.
        const wait = () => {
            timer = setTimeout(() => void ask(), (next.every ?? 5) * 1000);
        };
        const ask = async () => {
            try {
                const answer = await send('PUT', '/integrations/sign-in', `${name} could not be asked.`, {});
                if (!answer.allowed) {
                    if (!left) wait();
                    return;
                }
                draftSent();
                if (!left) router.visit('/integrations');
                // They closed the panel meanwhile, and the page behind it still has to show what came of it.
                else if (window.location.pathname === '/integrations') router.reload();
            } catch (problem) {
                setError(words(problem));
            }
        };
        wait();
        return () => {
            left = true;
            clearTimeout(timer);
        };
    }, [error, name, next.every]);
    return (
        <div className="flex-1 space-y-5 p-5 text-center">
            <p className="text-sm text-muted">
                Check that {name} shows this code, and allow it there. Never allow a code that somebody sent you.
            </p>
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

interface Asking {
    provider: string;
    organization: number;
    /** The connection it renews. */
    renews: number | undefined;
    settings: Partial<IntegrationRow['settings']>;
    /** Set where Tollgate is known at the service's own cloud, or is taken in by itself. */
    onePress: OnePress | undefined;
    /** Where the service sends the person back to. */
    comesBackTo: string;
    drafted: boolean;
    byToken: () => void;
}

/** Goes to the service, where the person allows Tollgate. There is no token to copy. */
export default function SignIn(asking: Asking) {
    return services[asking.provider].signIn?.sites ? <Sites {...asking} /> : <Steps {...asking} />;
}

/** The service's sites. Pressing one goes there. */
function Sites({ provider, organization, renews, settings, drafted, byToken }: Asking) {
    const { name, signIn: how } = services[provider];
    const [going, setGoing] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);
    const go = async (url: string) => {
        setGoing(url);
        setError(null);
        try {
            await signIn(organization, provider, { url, integration_id: renews });
        } catch (problem) {
            setError(words(problem));
        }
        setGoing(null);
    };
    return (
        <div className="flex flex-1 flex-col">
            <div className="flex-1 space-y-5 p-5">
                {drafted && <DraftNote next={`Press the address you use for ${name}.`} />}
                <div>
                    <h3 className="font-medium">Which address do you use for {name}?</h3>
                    <p className="mt-1 text-sm text-muted">
                        Press it, and you go there. You allow Tollgate to read, and come straight back.
                    </p>
                </div>
                <ul className="grid gap-2.5 sm:grid-cols-2">
                    {how?.sites?.map((site) => {
                        const used = settings.url === site.url;
                        return (
                            <li key={site.url}>
                                <button
                                    type="button"
                                    onClick={() => void go(site.url)}
                                    disabled={going !== null}
                                    className={`flex w-full items-center justify-between gap-3 rounded-xl border bg-white px-4 py-3 text-left hover:border-sign hover:bg-tint/60 disabled:opacity-60 ${used ? 'border-sign' : 'border-rule'}`}
                                >
                                    <span className="min-w-0 flex-1">
                                        <span className="block text-sm font-medium">{site.name}</span>
                                        <span className="block text-xs break-all text-muted">
                                            {site.url.replace('https://', '')}
                                        </span>
                                    </span>
                                    <Icon name="arrow" className="size-4 text-sign" />
                                </button>
                            </li>
                        );
                    })}
                </ul>
                {error && (
                    <p role="alert" className="text-sm text-stop">
                        {error}
                    </p>
                )}
            </div>
            <footer className="sticky bottom-0 border-t border-rule bg-white p-5">
                <button type="button" onClick={byToken} className="text-sm text-muted hover:text-sign hover:underline">
                    Use keys instead
                </button>
            </footer>
        </div>
    );
}

/** What a person should know before a sign-in goes through a server that isn't theirs. */
function Relayed({ service }: { service: string }) {
    return (
        <p className="text-sm text-muted">
            {service} answers only apps that have a secret. Tollgate’s sign-in server keeps it, and passes your sign-in
            on without storing it. Your code never goes there.
        </p>
    );
}

/** What has to be said or set up first, if anything, and the button that goes there. */
function Steps({ provider, organization, renews, settings, onePress, comesBackTo, drafted, byToken }: Asking) {
    const { signIn: how, address: asks, name } = services[provider];
    const [address, setAddress] = useState(settings.url ?? '');
    const [clientId, setClientId] = useState(settings.client_id ?? '');
    const [next, setNext] = useState<Next | null>(null);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    if (!how) return null;

    const there = how.on ?? name;
    const everyone = Boolean(asks?.everyone && !asks.found);
    // What the setup helper filled in, or where a connection that stopped goes on. Who changes one
    // that works may want another.
    const goesOn = Boolean(settings.problem) && address === (settings.url ?? '');
    const meant = drafted || goesOn ? placeOf(provider, settings) : undefined;
    // Tollgate's app at a service's cloud is unknown to a server of someone's own, which sends people back to a
    // page of its own.
    const own = isOwnServer(provider, address);
    const app = !onePress || own ? how.app : undefined;
    const backTo = own ? pageOf(address) && `${comesBackTo}/${pageOf(address)}` : comesBackTo;
    // An app they made there earlier may not know that page yet.
    const madeOne = own && !how.code && Boolean(settings.client_id);
    const byCode = app ? how.code : onePress === 'code';
    const go = async (event: FormEvent) => {
        event.preventDefault();
        setBusy(true);
        setError(null);
        try {
            const started = await signIn(organization, provider, {
                // A sign-in finds the address by itself.
                url: (asks?.found ? drafted && settings.url : address.trim()) || undefined,
                organization: (drafted && settings.organization) || undefined,
                client_id: app ? clientId.trim() : undefined,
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
    const press = `Continue on ${there}`;
    return (
        <form onSubmit={(event) => void go(event)} className="flex flex-1 flex-col">
            <div className="flex-1 space-y-6 p-5">
                {drafted && (
                    <DraftNote
                        next={meant || address || clientId ? `Check it, then press ${press}.` : `Press ${press}.`}
                    />
                )}
                <ol className="space-y-6">
                    {everyone && (
                        <Step number={1} title="Where is it?">
                            {place}
                        </Step>
                    )}
                    {app && (
                        <>
                            <Step number={first} title={`Tell ${name} about your Tollgate, once`}>
                                <p className="text-sm text-muted">
                                    {madeOne
                                        ? 'Open the app you made there, and add this address to come back to if it isn’t in it yet.'
                                        : app.how}
                                </p>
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
                                    {backTo && !how.code && <Copied label="Address to come back to" value={backTo} />}
                                    {!backTo && !how.code && (
                                        <li className="px-3 py-2 text-sm text-muted">
                                            Type your server’s address below, and the address to come back to stands
                                            here.
                                        </li>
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
                        number={first + (app ? 2 : 0)}
                        title={byCode ? `Allow Tollgate on ${there}` : `Allow Tollgate on ${there}, and come back`}
                    >
                        {meant && (
                            <p className="rounded-xl border border-rule bg-white px-4 py-3">
                                <span className="block text-xs text-muted">
                                    {name} {how.several?.one}
                                </span>
                                <span className="block font-mono text-sm break-all">{meant}</span>
                            </p>
                        )}
                        <p className="text-sm text-muted">
                            {there} asks you to log in and say yes. There is no token to copy, and you can take it back
                            there at any time.
                        </p>
                        {onePress === 'relayed' && <Relayed service={there} />}
                        {error && (
                            <p role="alert" className="text-sm text-stop">
                                {error}
                            </p>
                        )}
                    </Step>
                </ol>
                {asks && !asks.everyone && !asks.found && (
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
                    {busy ? `Opening ${there}…` : press}
                    {!busy && <Icon name="arrow" className="size-4" />}
                </button>
                <button type="button" onClick={byToken} className="text-sm text-muted hover:text-sign hover:underline">
                    Use a token instead
                </button>
            </footer>
        </form>
    );
}
