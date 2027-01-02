import { Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';

import { HiddenText } from '../../pages/Runs/Create';
import type { Project, Provider, TicketSource } from '../../types';
import { Icon } from '../icons';
import { ProjectMark } from '../projects/Mark';
import { useChoice } from '../projects/choice';
import { TicketPicker } from '../task/TicketPicker';
import { type Trackers, together } from '../task/tickets';
import { Attach } from './Attach';
import { type Said, type Taken, begun, isBeside, keep, takeIn, takeOut } from './begun';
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
    /** Where tickets can come from, for each organization. */
    trackers: Record<number, Trackers>;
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
    const { organizations, projects, trackers, from, ticket, words, ticketError, claudeWaits } = given;
    const { errors } = usePage().props;
    const { id: narrowed } = useChoice();
    const [kept] = useState(begun);
    const [organizationId, setOrganization] = useState(() => {
        const of = (project: number | null) => projects.find(({ id }) => id === project)?.organization_id;
        const wanted = of(from.project_id) ?? kept?.organization ?? of(narrowed);
        return (organizations.find(({ id }) => id === wanted) ?? organizations[0])?.id;
    });
    const organization = organizations.find(({ id }) => id === organizationId);
    const may = projects.filter(({ id }) => organization && mayRead(organization, id, claudeWaits));
    const [picked, setPicked] = useState(kept?.organization === organizationId ? kept.picked : null);
    // Most wishes touch a few projects, and the agent says which. So all of them are read to begin with.
    const chosen =
        picked?.filter((id) => may.some((project) => project.id === id)) ??
        may.slice(0, given.mostProjects).map(({ id }) => id);
    const [wanted, setWanted] = useState(kept?.place ?? null);
    const loaded: Taken | null =
        ticket && words !== null && from.project_id !== null ? { ...ticket, project_id: from.project_id, words } : null;
    const [said, setSaid] = useState(() => takeIn({ words: kept?.words ?? '', taken: kept?.taken ?? null }, loaded));
    const [files, setFiles] = useState<File[]>([]);
    const [away, setAway] = useState(kept?.files ?? []);
    const [none, setNone] = useState(false);
    const [asked, setAsked] = useState(false);
    const [working, setWorking] = useState(false);
    const question = useRef<HTMLDivElement>(null);
    useEffect(() => {
        setSaid((said) => takeIn(said, loaded));
        // It is another one once what it says or its name differs.
    }, [ticket?.provider, ticket?.reference, words]);
    useEffect(() => {
        if (organizationId === undefined) return;
        const names = [...away, ...files.map(({ name }) => name)];
        keep({ ...said, organization: organizationId, picked, place: wanted, files: names });
    }, [said, organizationId, picked, wanted, files, away]);

    if (organization === undefined || may.length === 0) {
        return <Nobody projects={projects.length} claudeWaits={organizations.length > 0 ? claudeWaits : null} />;
    }

    const room: Room = { files: given.mostFiles, bytes: given.mostBytes };
    const open = placesFor(organization, chosen, claudeWaits);
    const place = wanted && open.includes(wanted) ? wanted : open[0];
    const { taken } = said;
    const misses = speaksOfAFile(said.words) && files.length === 0 && !none;
    const beside = isBeside(said, loaded) ? loaded : null;
    const ready =
        said.words.trim() !== '' && !beside && chosen.length > 0 && chosen.length <= given.mostProjects && place;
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
                words: said.words,
                projects: chosen,
                place,
                files,
                ...(taken && {
                    ticket_project_id: taken.project_id,
                    ticket_provider: taken.provider,
                    ticket_reference: taken.reference,
                }),
            },
            {
                preserveScroll: 'errors',
                onStart: () => setWorking(true),
                onSuccess: () =>
                    keep({ words: '', taken: null, organization: 0, picked: null, place: null, files: [] }),
                onFinish: () => setWorking(false),
            },
        );
    };
    const look = (query: { project_id?: number; provider?: Provider; reference?: string }) =>
        router.get('/wishes', query, { preserveState: true, preserveScroll: true });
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
                                // A ticket belongs to the organization it was read for.
                                setSaid(takeOut(said));
                                if (ticket) look({});
                            }}
                            className={`min-h-10 rounded-lg border px-4 text-sm ${id === organization.id ? 'border-sign bg-tint font-medium text-sign' : 'border-rule hover:bg-paper'}`}
                        >
                            {name}
                        </button>
                    ))}
                </div>
            )}
            <div className="mb-5">
                <TicketPicker
                    key={organization.id}
                    label="Where does the wish come from?"
                    drop={() => {
                        setSaid(takeOut(said));
                        if (ticket) look({});
                    }}
                    trackers={trackers[organization.id]}
                    projects={projects.filter((project) => project.organization_id === organization.id)}
                    organization={organization.id}
                    first={from.provider ?? taken?.provider ?? null}
                    ticket={ticket ?? taken}
                    error={ticketError}
                    load={(project, provider, reference) => look({ project_id: project, provider, reference })}
                    back={{ to: 'your wish', path: (provider) => `/wishes?provider=${provider}` }}
                />
            </div>
            <label htmlFor="words" className="mb-1.5 block font-medium">
                What should be possible afterwards?
            </label>
            {beside && <Beside loaded={beside} said={said} say={setSaid} />}
            <textarea
                id="words"
                value={said.words}
                onChange={(event) => setSaid({ ...said, words: event.target.value })}
                rows={6}
                maxLength={20000}
                dir="auto"
                placeholder="In your own words, or your client’s. How it is built is not your part."
                className="w-full rounded-lg border border-rule p-3"
            />
            {errors.words && <p className="mt-1 text-sm text-stop">{errors.words}</p>}
            {taken && taken.hidden.length > 0 && <HiddenText items={taken.hidden} />}

            <div className="mt-3">
                <Attach
                    files={files}
                    onChange={(files) => {
                        setFiles(files);
                        setAway([]);
                    }}
                    room={room}
                    error={errors.files}
                />
                {away.length > 0 && (
                    <p className="mt-2 text-sm">
                        <span className="font-medium">Attach {together(away)} again.</span>{' '}
                        <span className="text-muted">A browser doesn’t keep files while you are on another page.</span>
                    </p>
                )}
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
                    {beside
                        ? `Say above what should happen with the words of ${beside.reference}.`
                        : chosen.length > given.mostProjects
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

/** What a ticket says, for someone who already wrote something. */
function Beside({ loaded, said, say }: { loaded: Taken; said: Said; say: (said: Said) => void }) {
    const button = 'min-h-10 rounded-lg border border-rule bg-white px-4 font-medium hover:border-sign hover:text-sign';
    return (
        <div
            role="alert"
            className="mb-2 flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border border-sign/30 bg-tint px-4 py-3 text-sm"
        >
            <p className="min-w-0 flex-1 basis-64">
                <span className="font-medium">You already wrote something.</span> What should happen with the words of{' '}
                {loaded.reference}?
            </p>
            <div className="flex flex-wrap gap-2">
                <button
                    type="button"
                    onClick={() => say({ words: `${said.words.trim()}\n\n${loaded.words}`, taken: loaded })}
                    className={button}
                >
                    Add them to mine
                </button>
                <button type="button" onClick={() => say({ words: loaded.words, taken: loaded })} className={button}>
                    Replace mine
                </button>
            </div>
        </div>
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
