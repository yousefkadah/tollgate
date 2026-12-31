import { router } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Icon } from '../icons';
import { type Door, doorNames } from './door';

/** The app that is to let people in, once someone else agrees. */
export interface AskedFor {
    id: number;
    door: Door;
    /** The company's domain, or its organization at GitHub. */
    named: string;
    /** The company's own ID there. */
    company: string;
    app_id: string;
    /** The app's page at GitHub. */
    page: string | null;
    /** The app that lets people in until then. */
    instead_of: string | null;
    /** Whether someone in charge signed in with it. */
    tried: boolean;
    asked_by: string | null;
    yours: boolean;
    may_approve: boolean;
    /** Whether whoever asked isn't in charge anymore, so that nobody can agree to it. */
    stale: boolean;
    /** The accounts at GitHub the repositories come from, if the app is at another one. */
    works_with: string[];
    /** Which app they read about. */
    stamp: string;
}

/** Microsoft's own list of a company's apps, by the short address its guides use. */
export const APPS = 'https://go.microsoft.com/fwlink/?linkid=2083908';

/** What a second person reads before they say yes or no. */
export default function AskedApp({ asked }: { asked: AskedFor }) {
    const { id, may_approve: may, yours } = asked;
    const name = doorNames[asked.door];
    return (
        <div className={`rounded-xl border bg-white p-4 text-sm shadow-sm ${may ? 'border-amber' : 'border-rule'}`}>
            <div className="flex flex-wrap items-start gap-3">
                <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-amber/25 text-ink">
                    <Icon name="key" />
                </span>
                <div className="min-w-0 flex-1 basis-56">
                    <p className="font-medium">
                        {asked.instead_of ? `Another app for signing in with ${name}` : `Signing in with ${name}`}
                    </p>
                    <p className="text-muted">
                        {asked.stale
                            ? `${asked.asked_by ?? 'Whoever asked'} isn’t in charge here anymore, so nobody can agree to it. Someone who is has to set it up again.`
                            : yours
                              ? 'You asked and it works. Someone else who approves rules has to agree.'
                              : `${asked.asked_by ?? 'Someone'} asks, and it works. ${may ? 'You can agree to it.' : 'Someone else who approves rules has to agree.'}`}
                    </p>
                </div>
                <div className="flex flex-wrap gap-2">
                    {may && (
                        <button
                            type="button"
                            onClick={() => router.post(`/sign-in-apps/${id}/approval`, { stamp: asked.stamp })}
                            className="flex min-h-9 items-center gap-1.5 rounded-lg bg-sign px-3.5 font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name="check" />
                            Agree
                        </button>
                    )}
                    <TakeBack asked={asked} />
                </div>
            </div>
            <dl className="mt-3 grid grid-cols-1 gap-x-6 gap-y-2 border-t border-rule pt-3 sm:grid-cols-2">
                <Fact name={asked.door === 'github' ? 'Organization' : 'Company'} value={asked.named} />
                <Fact
                    name={asked.door === 'github' ? 'Client ID' : 'Application (client) ID'}
                    value={asked.app_id}
                    mono
                />
                {asked.instead_of && <Fact name="Until then" value={asked.instead_of} mono />}
            </dl>
            {may && asked.works_with.length > 0 && (
                <p role="alert" className="mt-3 rounded-lg border border-amber bg-amber/10 px-3.5 py-3">
                    Your repositories come from {names(asked.works_with)}, not from {asked.named}. Agree only if{' '}
                    {asked.named} is your company’s too.
                </p>
            )}
            {may && (
                <div className="mt-3 rounded-lg bg-paper px-3.5 py-3">
                    <p>
                        Everyone who signs in with {name} trusts this app. Whoever owns it there could sign in as any of
                        them, you included. So look before you agree:
                    </p>
                    <ol className="mt-2 list-decimal space-y-1 pl-5">
                        {asked.door === 'github' ? <LookAtGitHub asked={asked} /> : <LookAtMicrosoft />}
                    </ol>
                </div>
            )}
        </div>
    );
}

const names = (all: string[]) => new Intl.ListFormat('en').format(all);

function LookAtMicrosoft() {
    return (
        <>
            <li>
                Open <There href={APPS}>App registrations at Microsoft</There> and find this ID.
            </li>
            <li>Open Owners. Best is someone who looks after your Microsoft and approves nothing in Tollgate.</li>
        </>
    );
}

function LookAtGitHub({ asked: { page, named } }: { asked: AskedFor }) {
    return (
        <>
            <li>
                Open {page ? <There href={page}>the app at GitHub</There> : 'the app at GitHub'} and check that it
                belongs to {named}.
            </li>
            <li>
                Look at{' '}
                <There href={`https://github.com/orgs/${encodeURIComponent(named)}/people?query=role%3Aowner`}>
                    who owns {named}
                </There>
                . Best is someone who looks after your GitHub and approves nothing in Tollgate.
            </li>
        </>
    );
}

function There({ href, children }: { href: string; children: ReactNode }) {
    return (
        <a href={href} target="_blank" rel="noreferrer" className="text-sign hover:underline">
            {children}
        </a>
    );
}

export function TakeBack({ asked }: { asked: AskedFor }) {
    return (
        <button
            type="button"
            onClick={() => router.delete(`/sign-in-apps/${asked.id}/approval`, { preserveScroll: true })}
            className="min-h-9 rounded-lg border border-rule bg-white px-3.5 text-sm font-medium hover:border-stop hover:text-stop"
        >
            {asked.yours || !asked.tried ? 'Take it back' : 'Turn it down'}
        </button>
    );
}

function Fact({ name, value, mono = false }: { name: string; value: string; mono?: boolean }) {
    return (
        <div className="min-w-0">
            <dt className="text-xs text-muted">{name}</dt>
            <dd className={`break-all ${mono ? 'font-mono text-xs leading-5' : ''}`}>{value}</dd>
        </div>
    );
}
