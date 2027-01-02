import { Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';

import { HiddenText } from '../../pages/Runs/Create';
import type { Project, Provider, TicketSource } from '../../types';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { ProjectMark } from '../projects/Mark';
import { useChoice } from '../projects/choice';
import { TicketPicker } from '../task/TicketPicker';
import type { System } from '../task/tasks';
import { Attach } from './Attach';
import { type Room, speaksOfAFile, tooMuch } from './files';
import type { Place } from './types';

/** An organization this person may have an agent read for. */
export interface Readable {
    id: number;
    name: string;
    /** The projects whose rules let Claude Code on a person's computer read them. */
    readable: number[];
    /** Those whose rules name an agent that reads in the sandbox. */
    sandboxed: number[];
}

/** What a form for a new wish is made of. */
export interface ForNew {
    organizations: Readable[];
    projects: Project[];
    /** The system its organization built itself, for each project that can get a task from one. */
    systems: Record<number, System>;
    /** What the address names. */
    from: { project_id: number | null; provider: Provider | null; reference: string | null };
    ticket: TicketSource | null;
    /** What that ticket says. */
    words: string | null;
    ticketError: string | null;
    /** Why Claude Code can't be started for this person, if it can't. */
    claudeWaits: string | null;
    mostProjects: number;
    mostFiles: number;
    mostBytes: number;
}

const places: Record<Place, { label: string; note: string }> = {
    own_computer: { label: 'My computer', note: 'Your own Claude Code reads them. It uses some of your Claude plan.' },
    sandbox: { label: 'Sandbox', note: 'The agent your rules name reads them on the server.' },
};

/** Where an agent can read all of the projects `chosen`. Their own Claude Code comes first. */
export const placesFor = ({ readable, sandboxed }: Readable, chosen: number[], claudeWaits: string | null): Place[] =>
    (['own_computer', 'sandbox'] as const).filter((place) =>
        place === 'sandbox'
            ? chosen.every((id) => sandboxed.includes(id))
            : claudeWaits === null && chosen.every((id) => readable.includes(id)),
    );

/** The form for a wish: its words or a ticket, the files that belong to it, and the projects it may touch. */
export function NewWish(given: ForNew) {
    const { organizations, projects, systems, from, ticket, words, ticketError, claudeWaits } = given;
    const { errors } = usePage().props;
    const { id: narrowed } = useChoice();
    const [organizationId, setOrganization] = useState(
        () =>
            organizations.find((one) => projects.find(({ id }) => id === narrowed)?.organization_id === one.id)?.id ??
            organizations[0]?.id,
    );
    const organization = organizations.find(({ id }) => id === organizationId);
    const may = projects.filter(({ id }) => organization && mayRead(organization, id, claudeWaits));
    const [picked, setPicked] = useState<number[] | null>(null);
    // Most wishes touch a few projects, and the agent says which. So all of them are read to begin with.
    const chosen = picked ?? may.slice(0, given.mostProjects).map(({ id }) => id);
    const [wanted, setWanted] = useState<Place | null>(null);
    const [said, setSaid] = useState(words ?? '');
    const [files, setFiles] = useState<File[]>([]);
    const [none, setNone] = useState(false);
    const [asked, setAsked] = useState(false);
    const [working, setWorking] = useState(false);
    const [trackers, setTrackers] = useState(from.provider !== null);
    const [ticketProject, setTicketProject] = useState(from.project_id ?? narrowed ?? projects[0]?.id);
    const question = useRef<HTMLDivElement>(null);
    useEffect(() => {
        if (words !== null) setSaid(words);
    }, [words]);

    if (organization === undefined || may.length === 0) {
        return <Nobody projects={projects.length} claudeWaits={organizations.length > 0 ? claudeWaits : null} />;
    }

    const room: Room = { files: given.mostFiles, bytes: given.mostBytes };
    const open = placesFor(organization, chosen, claudeWaits);
    const place = wanted && open.includes(wanted) ? wanted : open[0];
    const misses = speaksOfAFile(said) && files.length === 0 && !none;
    const ready = said.trim() !== '' && chosen.length > 0 && chosen.length <= given.mostProjects && place;
    const send = (event: FormEvent) => {
        event.preventDefault();
        if (!ready || tooMuch(files, room)) return;
        if (misses) {
            setAsked(true);
            question.current?.querySelector('button')?.focus();
            return;
        }
        router.post(
            '/wishes',
            {
                organization_id: organization.id,
                words: said,
                projects: chosen,
                place,
                files,
                ...(ticket && {
                    ticket_project_id: from.project_id,
                    ticket_provider: ticket.provider,
                    ticket_reference: ticket.reference,
                }),
            },
            { preserveScroll: 'errors', onStart: () => setWorking(true), onFinish: () => setWorking(false) },
        );
    };
    const load = (provider: Provider, reference: string) =>
        router.get(
            '/wishes',
            { project_id: ticketProject, provider, reference },
            { preserveState: true, preserveScroll: true },
        );
    return (
        <form onSubmit={send} className="rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5">
            {organizations.length > 1 && (
                <div className="mb-4 flex flex-wrap gap-2" role="group" aria-label="Organization">
                    {organizations.map(({ id, name }) => (
                        <button
                            key={id}
                            type="button"
                            aria-pressed={id === organization.id}
                            onClick={() => {
                                setOrganization(id);
                                setPicked(null);
                            }}
                            className={`min-h-10 rounded-lg border px-4 text-sm ${id === organization.id ? 'border-sign bg-tint font-medium text-sign' : 'border-rule hover:bg-paper'}`}
                        >
                            {name}
                        </button>
                    ))}
                </div>
            )}
            <div className="mb-1.5 flex flex-wrap items-end justify-between gap-x-4 gap-y-2">
                <label htmlFor="words" className="font-medium">
                    What should be possible afterwards?
                </label>
                <button
                    type="button"
                    aria-expanded={trackers}
                    onClick={() => setTrackers(!trackers)}
                    className="flex items-center gap-1.5 text-sm font-medium text-sign underline-offset-2 hover:underline"
                >
                    <Icon name="ticket" className="size-4" />
                    Take it from a ticket
                </button>
            </div>
            {trackers && (
                <div className="mb-3">
                    <TicketPicker
                        projects={projects}
                        systems={systems}
                        project={ticketProject}
                        pickProject={setTicketProject}
                        from={from}
                        ticket={ticket}
                        load={load}
                    />
                    {ticketError && (
                        <p role="alert" className="mt-2 text-sm text-stop">
                            {ticketError}
                        </p>
                    )}
                </div>
            )}
            {ticket && (
                <p className="mb-2 flex flex-wrap items-center gap-2 text-sm text-muted">
                    <Logo service={ticket.provider} name={ticket.provider} bare size="size-4" />
                    <span>
                        From{' '}
                        <a href={ticket.url} target="_blank" rel="noreferrer" className="text-sign hover:underline">
                            {ticket.reference}
                        </a>
                        . Change or add what you like.
                    </span>
                </p>
            )}
            <textarea
                id="words"
                value={said}
                onChange={(event) => setSaid(event.target.value)}
                rows={6}
                maxLength={20000}
                dir="auto"
                placeholder="In your own words, or your client’s. How it is built is not your part."
                className="w-full rounded-lg border border-rule p-3"
            />
            {errors.words && <p className="mt-1 text-sm text-stop">{errors.words}</p>}
            {ticket && ticket.hidden.length > 0 && <HiddenText items={ticket.hidden} />}

            <div className="mt-3">
                <Attach files={files} onChange={setFiles} room={room} error={errors.files} />
            </div>
            <div ref={question} role={asked ? 'alert' : undefined}>
                {misses && (
                    <div
                        className={`mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border px-4 py-3 text-sm ${asked ? 'border-amber bg-amber/25' : 'border-amber/60 bg-amber/10'}`}
                    >
                        <p className="min-w-0 flex-1 basis-64">
                            <span className="font-medium">Your words seem to speak of a file.</span> Attach it above, or
                            the agent has to guess what is in it.
                        </p>
                        <button
                            type="button"
                            onClick={() => setNone(true)}
                            className="min-h-10 rounded-lg border border-rule bg-white px-4 font-medium hover:bg-paper"
                        >
                            There is no file
                        </button>
                    </div>
                )}
            </div>

            <fieldset className="mt-5 min-w-0">
                <legend className="mb-1 font-medium">Projects to read</legend>
                <p className="mb-2 text-sm text-muted">The agent finds out which of them have to change.</p>
                <div className="flex flex-wrap gap-2">
                    {may.map(({ id, name }) => (
                        <label
                            key={id}
                            className="flex min-h-10 cursor-pointer items-center gap-2 rounded-lg border border-rule px-3 text-sm hover:bg-paper has-checked:border-sign has-checked:bg-tint"
                        >
                            <input
                                type="checkbox"
                                checked={chosen.includes(id)}
                                onChange={(event) =>
                                    setPicked(
                                        event.target.checked ? [...chosen, id] : chosen.filter((other) => other !== id),
                                    )
                                }
                            />
                            <ProjectMark id={id} />
                            {name}
                        </label>
                    ))}
                </div>
            </fieldset>
            {errors.projects && <p className="mt-2 text-sm text-stop">{errors.projects}</p>}

            {open.length > 1 && chosen.length > 0 && (
                <div className="mt-4 flex flex-wrap gap-2" role="group" aria-label="Where the agent reads them">
                    {open.map((name) => (
                        <button
                            key={name}
                            type="button"
                            aria-pressed={name === place}
                            onClick={() => setWanted(name)}
                            className={`min-h-10 rounded-lg border px-4 text-sm ${name === place ? 'border-sign bg-tint font-medium text-sign' : 'border-rule hover:bg-paper'}`}
                        >
                            {places[name].label}
                        </button>
                    ))}
                </div>
            )}
            <div className="mt-5 flex flex-wrap items-center gap-x-4 gap-y-2">
                <button
                    type="submit"
                    disabled={working || !ready}
                    className="flex min-h-11 items-center gap-2 rounded-lg bg-sign px-5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                >
                    <Icon name="lessons" />
                    Read my projects
                </button>
                <p className="min-w-0 flex-1 basis-64 text-sm text-muted">
                    {chosen.length > given.mostProjects
                        ? `At most ${given.mostProjects} projects at once.`
                        : chosen.length === 0
                          ? 'Pick at least one project.'
                          : place
                            ? `${places[place].note} It changes nothing, and no task starts before you say yes.`
                            : 'Your rules don’t let one agent read all of these. Pick fewer.'}
                </p>
            </div>
            {errors.place && (
                <p role="alert" className="mt-3 text-sm text-stop">
                    {errors.place}
                </p>
            )}
        </form>
    );
}

const mayRead = ({ readable, sandboxed }: Readable, id: number, claudeWaits: string | null) =>
    sandboxed.includes(id) || (claudeWaits === null && readable.includes(id));

/** Why no agent can read for this person, and what helps. */
function Nobody({ projects, claudeWaits }: { projects: number; claudeWaits: string | null }) {
    return (
        <div className="rounded-xl border border-dashed border-rule bg-white p-6 text-sm">
            {projects === 0 ? (
                <p>
                    A wish needs a project that agents may work on.{' '}
                    <Link href="/projects" className="font-medium text-sign underline-offset-2 hover:underline">
                        Add one first
                    </Link>
                </p>
            ) : claudeWaits !== null ? (
                <p>{claudeWaits}</p>
            ) : (
                <p>
                    Your rules name no agent that reads these projects, and don’t let Claude Code on a person’s computer
                    read them.{' '}
                    <Link href="/rule-sets" className="font-medium text-sign underline-offset-2 hover:underline">
                        Someone who writes rules can allow either
                    </Link>
                </p>
            )}
        </div>
    );
}
