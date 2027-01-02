import { router } from '@inertiajs/react';
import { type ReactNode, useEffect, useId, useState } from 'react';

import type { Project, Provider, TicketSource } from '../../types';
import { Icon } from '../icons';
import { useConnect } from '../integrations/useConnect';
import { Logo } from '../logos';
import { arrive, leave } from './comingBack';
import TicketList from './TicketList';
import { type Tracker, type Trackers, together } from './tickets';

/**
 * Where a task or a wish gets its words from: a person writes them, or they pick an open ticket of a tracker. One
 * that isn't connected can be connected from here.
 */
export function TicketPicker({
    label,
    trackers,
    projects,
    organization,
    first,
    ticket,
    error,
    load,
    drop,
    back,
}: {
    /** What the choice is about. */
    label: string;
    trackers: Trackers | undefined;
    /** The projects it is for, all of one organization. */
    projects: Project[];
    organization: number;
    /** The tracker that is open to begin with. */
    first: Provider | null;
    /** The ticket that is loaded. */
    ticket: TicketSource | null;
    /** Why the one that was picked can't be read. */
    error: string | null;
    load: (project: number, provider: Provider, reference: string) => void;
    /** Does without the ticket, where someone can write it themselves instead. */
    drop?: () => void;
    /** Where someone goes on once they connected a tracker. */
    back: { to: string; path: (provider: Provider) => string };
}) {
    const loaded = ticket && `${ticket.provider} ${ticket.reference}`;
    /** The tracker whose list is open. */
    const [looks, setLooks] = useState(loaded ? null : first);
    const names = useId();
    useEffect(arrive, []);
    useEffect(() => {
        if (loaded) setLooks(null);
    }, [loaded]);
    const { all, may_connect: mayConnect } = trackers ?? { all: [], may_connect: false };
    const connected = all.filter((one) => one.connected);
    const missing = all.filter((one) => !one.connected);
    const tracker = connected.find(({ provider }) => provider === looks);
    const chosen = tracker?.provider ?? ticket?.provider;
    return (
        <div>
            <p id={names} className="mb-2 font-medium">
                {label}
            </p>
            <div
                role="group"
                aria-labelledby={names}
                className="grid grid-cols-2 gap-2 sm:grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))]"
            >
                {drop && (
                    <Tile
                        chosen={chosen === undefined}
                        press={() => {
                            setLooks(null);
                            if (ticket) drop();
                        }}
                        name="Write it myself"
                    >
                        <Icon name="edit" className="size-5 text-sign" />
                    </Tile>
                )}
                {connected.map(({ provider, name }) => (
                    <Tile key={provider} chosen={provider === chosen} press={() => setLooks(provider)} name={name}>
                        <Logo service={provider} name="" bare size="size-6" />
                    </Tile>
                ))}
                {mayConnect &&
                    missing.map((one) => (
                        <ToConnect key={one.provider} tracker={one} organization={organization} back={back} />
                    ))}
            </div>
            {!mayConnect && missing.length > 0 && (
                <p className="mt-2 text-xs text-muted">
                    {together(missing.map(({ name }) => name))} {missing.length === 1 ? 'isn’t' : 'aren’t'} connected. A
                    chief engineer can do that on the Integrations page.
                </p>
            )}
            {ticket && (
                <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-sign/40 bg-tint px-4 py-2.5 text-sm">
                    <Icon name="check" className="size-4 shrink-0 text-sign" />
                    <p className="min-w-0 flex-1 basis-56 break-words" dir="auto">
                        <a
                            href={ticket.url}
                            target="_blank"
                            rel="noreferrer"
                            className="font-mono text-sign hover:underline"
                        >
                            {ticket.reference}
                        </a>{' '}
                        {ticket.title}
                    </p>
                    <button
                        type="button"
                        onClick={() => setLooks(tracker ? null : ticket.provider)}
                        className="min-h-10 rounded-lg border border-rule bg-white px-4 font-medium hover:border-sign hover:text-sign"
                    >
                        {tracker ? 'Keep this one' : 'Pick another'}
                    </button>
                </div>
            )}
            {tracker && (
                <div className="mt-3">
                    <TicketList
                        key={tracker.provider}
                        tracker={tracker}
                        projects={projects}
                        chosen={ticket?.provider === tracker.provider ? ticket.reference : null}
                        pick={(project, reference) => {
                            if (loaded === `${tracker.provider} ${reference}`) setLooks(null);
                            else load(project, tracker.provider, reference);
                        }}
                    />
                </div>
            )}
            {error && (
                <p role="alert" className="mt-2 text-sm text-stop">
                    {error}
                </p>
            )}
        </div>
    );
}

function Tile({
    name,
    chosen,
    press,
    children,
}: {
    name: string;
    chosen: boolean;
    press: () => void;
    children: ReactNode;
}) {
    return (
        <button
            type="button"
            aria-pressed={chosen}
            onClick={press}
            className={`flex min-h-16 items-center gap-3 rounded-xl border px-3 text-left sm:px-4 text-sm font-medium ${
                chosen ? 'border-sign bg-tint text-sign ring-1 ring-sign' : 'border-rule bg-white hover:border-sign/60'
            }`}
        >
            <span className="grid size-6 shrink-0 place-items-center">{children}</span>
            <span className="min-w-0 break-words">{name}</span>
        </button>
    );
}

/** A tracker that isn't connected, and the press that connects it. */
function ToConnect({
    tracker: { provider, name, one_press: onePress },
    organization,
    back,
}: {
    tracker: Tracker;
    organization: number;
    back: { to: string; path: (provider: Provider) => string };
}) {
    const { connect, busy, error } = useConnect({
        provider,
        organization,
        onePress: onePress ?? undefined,
        open: () => router.visit(`/integrations?organization=${organization}&connect=${provider}`),
    });
    return (
        <button
            type="button"
            disabled={busy}
            onClick={() => {
                leave({ provider, path: back.path(provider), to: back.to });
                void connect();
            }}
            className="group flex min-h-16 items-center gap-3 rounded-xl border border-dashed border-muted/50 px-3 text-left sm:px-4 text-sm hover:border-solid hover:border-sign hover:bg-white disabled:opacity-60"
        >
            <span className="shrink-0 opacity-50 grayscale group-hover:opacity-100 group-hover:grayscale-0">
                <Logo service={provider} name="" bare size="size-6" />
            </span>
            <span className="min-w-0">
                <span className="block break-words text-muted">{name}</span>
                <span className="block font-medium text-sign">{busy ? 'Opening…' : 'Connect'}</span>
                {error && <span className="block text-xs text-stop">{error}</span>}
            </span>
        </button>
    );
}
