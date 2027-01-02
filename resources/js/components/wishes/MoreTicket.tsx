import { router } from '@inertiajs/react';
import { useState } from 'react';

import { HiddenText } from '../../pages/Runs/Create';
import type { Project, Provider, TicketSource } from '../../types';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { TicketPicker } from '../task/TicketPicker';
import type { Trackers } from '../task/tickets';
import type { Wish } from './types';

/** What a ticket is added to a wish with. */
export interface MoreTickets {
    trackers: Record<number, Trackers>;
    /** The projects whose tickets can be added, all of the wish's organization. */
    projects: Project[];
    /** What the address names. */
    from: { project_id: number | null; provider: Provider | null; reference: string | null };
    /** That ticket, or why it can't be read. */
    loaded: { ticket: TicketSource | null; error: string | null } | null;
}

/** Adds a ticket to a wish that has a plan already. It goes along when the plan is made again. */
export function MoreTicket({
    wish,
    trackers,
    projects,
    from,
    loaded,
    error,
}: MoreTickets & {
    wish: Wish;
    /** Why the last one was refused. */
    error: string | undefined;
}) {
    const [looks, setLooks] = useState(from.provider !== null && !loaded?.ticket);
    const organization = projects[0]?.organization_id;
    if (organization === undefined) return null;
    const ticket = loaded?.ticket ?? null;
    const look = (query: { project_id?: number; provider?: Provider; reference?: string }) =>
        router.get(`/wishes/${wish.id}`, query, {
            only: ['from', 'loaded'],
            preserveState: true,
            preserveScroll: true,
            replace: true,
        });
    const why = error ?? loaded?.error ?? null;
    if (ticket) {
        return (
            <div className="mt-2">
                <div className="flex items-center gap-3 rounded-lg bg-tint py-1 pr-1 pl-3 text-sm">
                    <Logo service={ticket.provider} name="" bare size="size-4" />
                    <p className="min-w-0 flex-1 break-words" dir="auto">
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
                        aria-label={`Take out ${ticket.reference}`}
                        onClick={() => {
                            setLooks(false);
                            look({});
                        }}
                        className="flex size-8 shrink-0 items-center justify-center rounded-md text-muted hover:bg-white hover:text-stop"
                    >
                        <Icon name="stop" className="size-4" />
                    </button>
                </div>
                {why && <Why>{why}</Why>}
                {ticket.hidden.length > 0 && <HiddenText items={ticket.hidden} />}
            </div>
        );
    }
    return (
        <div className="mt-2">
            <button
                type="button"
                aria-expanded={looks}
                onClick={() => setLooks(!looks)}
                className="flex min-h-10 items-center gap-2 rounded-lg border border-rule bg-white px-3 text-sm font-medium hover:bg-paper"
            >
                <Icon name="ticket" className="size-4" />
                Add a ticket
            </button>
            {looks && (
                <div className="mt-3 rounded-xl border border-rule p-3 sm:p-4">
                    <TicketPicker
                        label="Where is the ticket?"
                        trackers={trackers[organization]}
                        projects={projects}
                        organization={organization}
                        first={from.provider}
                        ticket={null}
                        error={why}
                        load={(project, provider, reference) => look({ project_id: project, provider, reference })}
                        back={{ to: 'your wish', path: (provider) => `/wishes/${wish.id}?provider=${provider}#note` }}
                    />
                </div>
            )}
        </div>
    );
}

function Why({ children }: { children: string }) {
    return (
        <p role="alert" className="mt-2 text-sm text-stop">
            {children}
        </p>
    );
}
