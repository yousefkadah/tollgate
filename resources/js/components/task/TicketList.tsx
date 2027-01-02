import { Link } from '@inertiajs/react';
import { type KeyboardEvent, useEffect, useState } from 'react';

import { send, words } from '../api';
import { Icon } from '../icons';
import { groupOf, groups } from '../progress';
import { ProjectMark } from '../projects/Mark';
import { useChoice } from '../projects/choice';
import {
    type List,
    type Open,
    type OpenTicket,
    type Tracker,
    exampleOf,
    isOver,
    listOf,
    listsOf,
    matching,
    numberOf,
    together,
    typed,
} from './tickets';
import type { Project } from '../../types';

interface Answer {
    /** What was asked, so an answer that comes late isn't taken for the one waited for. */
    asked: string;
    open?: Open;
    error?: string;
}

/** More lists than this are chosen from a menu. */
const MOST_TABS = 6;

/** The open tickets `tracker` has for work on `projects`. Pressing one loads it. */
export default function TicketList({
    tracker,
    projects,
    chosen,
    pick,
}: {
    tracker: Tracker;
    projects: Project[];
    /** The ticket that is loaded. */
    chosen: string | null;
    pick: (project: number, reference: string) => void;
}) {
    const { id: narrowed } = useChoice();
    const lists = listsOf(tracker, projects);
    const [wanted, setWanted] = useState(
        () => (listOf(chosen, lists) ?? lists.find(({ ofProject, project }) => ofProject && project === narrowed))?.key,
    );
    const list = lists.find(({ key }) => key === wanted) ?? lists[0];
    const [query, setQuery] = useState('');
    const [times, setTimes] = useState(0);
    const [answer, setAnswer] = useState<Answer | null>(null);
    const { name, provider } = tracker;
    const path = list && pathOf(provider, list);
    const asked = `${path} ${times}`;
    useEffect(() => {
        if (path === undefined) return;
        let left = false;
        void send('GET', path, `${name} could not be asked. Try again.`)
            .then((open) => ({ asked, open: open as unknown as Open }))
            .catch((error: unknown) => ({ asked, error: words(error) }))
            .then((answer) => {
                if (!left) setAnswer(answer);
            });
        return () => {
            left = true;
        };
    }, [asked, path, name]);
    const { open, error } = answer?.asked === asked ? answer : {};
    const again = () => setTimes(times + 1);
    const load = (reference: string) => pick((list ?? { project: projects[0].id }).project, reference);
    const tickets = open?.tickets ?? [];
    const other = typed(query, tracker, list?.before ?? '', tickets);
    // It stands in a form, which Enter would send.
    const enter = (event: KeyboardEvent) => {
        if (event.key !== 'Enter') return;
        event.preventDefault();
        const left = matching(tickets, query);
        if (other) load(other);
        else if (query.trim() && left.length === 1) load(left[0].reference);
    };
    return (
        <div className="overflow-hidden rounded-xl border border-rule bg-white">
            <div className="flex flex-wrap items-center gap-2 border-b border-rule bg-paper p-2">
                <Lists of={tracker} lists={lists} shown={list} show={setWanted} />
                <div className="flex min-w-0 flex-1 basis-56 items-center gap-2 rounded-lg border border-rule bg-white px-3 focus-within:border-sign">
                    <Icon name="ticket" className="size-4 shrink-0 text-muted" />
                    <input
                        value={query}
                        onChange={(event) => setQuery(event.target.value)}
                        onKeyDown={enter}
                        aria-label={`Search ${name}`}
                        placeholder={list ? 'Search, or type a number' : `Type one, such as ${exampleOf(tracker)}`}
                        autoComplete="off"
                        className="w-full min-w-0 py-2 text-sm outline-none"
                    />
                </div>
                {list && (
                    <button
                        type="button"
                        onClick={again}
                        className="grid size-10 place-items-center rounded-lg text-muted hover:bg-white hover:text-sign"
                        title="Read the list again"
                    >
                        <Icon name="retry" className="size-4" />
                        <span className="sr-only">Read the list again</span>
                    </button>
                )}
            </div>
            {list === undefined ? (
                <Tickets
                    tracker={tracker}
                    before=""
                    open={{ tickets: [], more: false, only: null }}
                    nothing={`${projects.length === 1 ? `${projects[0].name} isn’t` : 'None of your projects is'} on ${name}. You can still load an issue from there: type it above, such as ${exampleOf(tracker)}.`}
                    query={query}
                    chosen={chosen}
                    pick={load}
                />
            ) : open ? (
                <Tickets tracker={tracker} before={list.before} open={open} query={query} chosen={chosen} pick={load} />
            ) : error === undefined ? (
                <Reading from={name} />
            ) : (
                <>
                    <div role="alert" className="flex flex-wrap items-center gap-x-4 gap-y-2 p-4 text-sm">
                        <p className="min-w-0 flex-1 basis-56 text-stop">{error}</p>
                        <button
                            type="button"
                            onClick={again}
                            className="rounded-lg border border-rule bg-white px-4 py-2 hover:border-sign hover:text-sign"
                        >
                            Try again
                        </button>
                    </div>
                    {other && <Other reference={other} pick={load} />}
                </>
            )}
        </div>
    );
}

function pathOf(provider: string, { project, list }: List): string {
    return `/projects/${project}/tickets?${new URLSearchParams({ provider, ...(list && { list }) })}`;
}

/** The lists to choose from, where there are several. */
function Lists({
    of: { name },
    lists,
    shown,
    show,
}: {
    of: Tracker;
    lists: List[];
    shown: List | undefined;
    show: (key: string) => void;
}) {
    const label = `Lists in ${name}`;
    if (lists.length < 2) return null;
    if (lists.length > MOST_TABS) {
        return (
            <select
                value={shown?.key}
                onChange={(event) => show(event.target.value)}
                aria-label={label}
                className="min-h-10 max-w-full rounded-lg border border-rule bg-white px-3 text-sm"
            >
                {lists.map(({ key, name }) => (
                    <option key={key} value={key}>
                        {name}
                    </option>
                ))}
            </select>
        );
    }
    return (
        <div className="flex flex-wrap gap-1" role="group" aria-label={label}>
            {lists.map(({ key, name, project, ofProject }) => (
                <button
                    key={key}
                    type="button"
                    aria-pressed={key === shown?.key}
                    onClick={() => show(key)}
                    className={`flex min-h-10 items-center gap-2 rounded-lg px-3 py-1.5 text-sm ${
                        key === shown?.key ? 'bg-white font-medium text-sign shadow-sm' : 'hover:bg-white/60'
                    }`}
                >
                    {ofProject && <ProjectMark id={project} />}
                    {name}
                </button>
            ))}
        </div>
    );
}

function Reading({ from }: { from: string }) {
    return (
        <div role="status">
            <span className="sr-only">Reading the tickets from {from}</span>
            <ul aria-hidden="true" className="divide-y divide-rule">
                {['w-3/5', 'w-2/5', 'w-1/2'].map((width) => (
                    <li key={width} className="space-y-2 px-4 py-3.5 motion-safe:animate-pulse">
                        <span className={`block h-3.5 rounded bg-rule ${width}`} />
                        <span className="block h-2.5 w-1/4 rounded bg-rule/60" />
                    </li>
                ))}
            </ul>
        </div>
    );
}

/** The tickets that `query` leaves, and the one it is the number of. */
export function Tickets({
    tracker,
    before,
    open: { tickets, more, only },
    nothing = 'Nothing is open here. To load a finished one, type its number above.',
    query,
    chosen,
    pick,
}: {
    tracker: Tracker;
    /** What stands before the number of each ticket on the list. */
    before: string;
    open: Open;
    /** What is said where the list is empty. */
    nothing?: string;
    query: string;
    chosen: string | null;
    pick: (reference: string) => void;
}) {
    const shown = matching(tickets, query);
    const other = typed(query, tracker, before, tickets);
    return (
        <>
            {shown.length > 0 && (
                <ul className="max-h-96 divide-y divide-rule overflow-y-auto">
                    {shown.map((ticket) => (
                        <Row key={ticket.reference} ticket={ticket} chosen={ticket.reference === chosen} pick={pick} />
                    ))}
                </ul>
            )}
            {other && <Other reference={other} pick={pick} says="It isn’t among the open ones here." />}
            {shown.length === 0 && !other && only?.length !== 0 && (
                <p className="p-4 text-sm text-muted">
                    {tickets.length === 0 ? nothing : 'Nothing here fits that. Try other words, or type a number.'}
                </p>
            )}
            {only && <Only tracker={tracker} places={only} />}
            {more && (
                <p className="border-t border-rule bg-paper px-4 py-2.5 text-xs text-muted">
                    Not all of them are listed here. To load another one, type its number.
                </p>
            )}
        </>
    );
}

/** Loads a ticket that isn't listed, by its number. */
function Other({ reference, says, pick }: { reference: string; says?: string; pick: (reference: string) => void }) {
    return (
        <button
            type="button"
            onClick={() => pick(reference)}
            className="flex w-full items-center gap-3 border-t border-rule px-4 py-3 text-left text-sm first:border-t-0 hover:bg-tint/60"
        >
            <Icon name="arrow" className="size-4 shrink-0 text-sign" />
            <span className="min-w-0">
                <span className="block font-medium">
                    Load <span className="font-mono break-all">{reference}</span>
                </span>
                {says && <span className="block text-xs text-muted">{says}</span>}
            </span>
        </button>
    );
}

/** Why this person isn't shown everything that is open there. */
function Only({ tracker, places }: { tracker: Tracker; places: string[] }) {
    const number = `type its number, such as ${exampleOf(tracker)}`;
    if (places.length === 0) {
        return (
            <p className="p-4 text-sm text-muted">
                No work here has come from {tracker.name} yet, so Tollgate doesn’t list what is open there. To load a
                ticket, {number}.
            </p>
        );
    }
    return (
        <p className="border-t border-rule bg-paper px-4 py-2.5 text-xs text-muted">
            You see the tickets of {together(places)}, because work here already comes from there. To load another one,{' '}
            {number}.
        </p>
    );
}

function Row({ ticket, chosen, pick }: { ticket: OpenTicket; chosen: boolean; pick: (reference: string) => void }) {
    const { reference, title, status, priority, assignee, taken, project, due, run } = ticket;
    const who = assignee ?? (taken ? 'Somebody has it' : taken === false && 'Nobody yet');
    const group = run && groups.find(({ key }) => key === groupOf[run.status]);
    const late = isOver(due, new Date());
    return (
        <li className={`flex items-center gap-2 pr-3 ${chosen ? 'bg-tint' : 'hover:bg-tint/60'}`}>
            <button
                type="button"
                aria-pressed={chosen}
                onClick={() => pick(reference)}
                className="flex min-w-0 flex-1 gap-3 py-3 pl-4 text-left"
            >
                <span
                    className={`mt-0.5 grid size-5 shrink-0 place-items-center rounded-full ${chosen ? 'bg-sign text-white' : 'border border-muted/50 text-transparent'}`}
                >
                    <Icon name="check" className="size-3" />
                </span>
                <span className="min-w-0 flex-1">
                    <span className="block text-sm font-medium break-words" dir="auto">
                        {title}
                    </span>
                    <span className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
                        <span className="font-mono">
                            {reference.includes('#') ? `#${numberOf(reference)}` : reference}
                        </span>
                        {status && (
                            <span className="rounded-full border border-rule bg-white px-2 py-0.5 text-ink">
                                {status}
                            </span>
                        )}
                        {priority && <span>Priority {priority}</span>}
                        {who && <span>{who}</span>}
                        {project && <span className="break-words">{project}</span>}
                        {due && (
                            <span className={late ? 'font-medium text-stop' : undefined}>
                                {late ? 'Was due' : 'Due'} {due}
                            </span>
                        )}
                    </span>
                </span>
            </button>
            {run && group && (
                <Link
                    href={`/runs/${run.id}`}
                    className="flex min-h-10 shrink-0 items-center gap-2 rounded-lg border border-rule bg-white px-2.5 text-xs hover:border-sign hover:text-sign"
                >
                    <span className={`size-2 rounded-full ${group.dot}`} />
                    <span>
                        Run {run.id}
                        <span className="block text-muted">{group.label}</span>
                    </span>
                </Link>
            )}
        </li>
    );
}
