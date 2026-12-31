import { Link } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { send, words } from '../api';
import { Icon } from '../icons';
import { groupOf, groups } from '../progress';
import { type Open, type OpenTask, type System, isOver, listName, listOf, matching, numberOf, typed } from './tasks';

interface Answer {
    /** What was asked, so an answer that comes late isn't taken for the one waited for. */
    asked: string;
    open?: Open;
    error?: string;
}

/** The open tasks in an organization's own system. Pressing one loads it. */
export default function TaskPicker({
    project,
    system,
    chosen,
    pick,
}: {
    project: number;
    system: System;
    /** The task that is loaded. */
    chosen: string | null;
    pick: (reference: string) => void;
}) {
    const [list, setList] = useState(listOf(chosen, system.lists) ?? system.lists[0]);
    const [query, setQuery] = useState('');
    const [times, setTimes] = useState(0);
    const [answer, setAnswer] = useState<Answer | null>(null);
    const asked = `${project}/${list}/${times}`;
    useEffect(() => {
        let left = false;
        const path = `/projects/${project}/tasks?${new URLSearchParams({ list })}`;
        void send('GET', path, `${system.name} could not be asked. Try again.`)
            .then((open) => ({ asked, open: open as unknown as Open }))
            .catch((error: unknown) => ({ asked, error: words(error) }))
            .then((answer) => {
                if (!left) setAnswer(answer);
            });
        return () => {
            left = true;
        };
    }, [asked, list, project, system.name]);
    const { open, error } = answer?.asked === asked ? answer : {};
    return (
        <div className="overflow-hidden rounded-xl border border-rule">
            <div className="flex flex-wrap items-center gap-2 border-b border-rule bg-paper p-2">
                {system.lists.length > 1 && (
                    <div className="flex flex-wrap gap-1" role="group" aria-label={`Lists in ${system.name}`}>
                        {system.lists.map((one) => (
                            <button
                                key={one}
                                type="button"
                                aria-pressed={one === list}
                                onClick={() => setList(one)}
                                className={`min-h-10 rounded-lg px-3 py-1.5 text-sm ${
                                    one === list ? 'bg-white font-medium text-sign shadow-sm' : 'hover:bg-white/60'
                                }`}
                            >
                                {listName(one)}
                            </button>
                        ))}
                    </div>
                )}
                <div className="flex min-w-0 flex-1 basis-56 items-center gap-2 rounded-lg border border-rule bg-white px-3 focus-within:border-sign">
                    <Icon name="ticket" className="size-4 shrink-0 text-muted" />
                    <input
                        value={query}
                        onChange={(event) => setQuery(event.target.value)}
                        aria-label={`Search ${listName(list).toLowerCase()}`}
                        placeholder="Search, or type a number"
                        autoComplete="off"
                        className="w-full min-w-0 py-2 text-sm outline-none"
                    />
                </div>
                <button
                    type="button"
                    onClick={() => setTimes(times + 1)}
                    className="grid size-10 place-items-center rounded-lg text-muted hover:bg-white hover:text-sign"
                    title="Read the list again"
                >
                    <Icon name="retry" className="size-4" />
                    <span className="sr-only">Read the list again</span>
                </button>
            </div>
            {open ? (
                <Tasks list={list} open={open} query={query} chosen={chosen} pick={pick} />
            ) : error === undefined ? (
                <Reading from={system.name} />
            ) : (
                <div role="alert" className="flex flex-wrap items-center gap-x-4 gap-y-2 p-4 text-sm">
                    <p className="min-w-0 flex-1 basis-56 text-stop">{error}</p>
                    <button
                        type="button"
                        onClick={() => setTimes(times + 1)}
                        className="rounded-lg border border-rule bg-white px-4 py-2 hover:border-sign hover:text-sign"
                    >
                        Try again
                    </button>
                </div>
            )}
        </div>
    );
}

function Reading({ from }: { from: string }) {
    return (
        <div role="status">
            <span className="sr-only">Reading the tasks from {from}</span>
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

/** The tasks that `query` leaves, and the one it is the number of. */
export function Tasks({
    list,
    open: { tasks, more },
    query,
    chosen,
    pick,
}: {
    list: string;
    open: Open;
    query: string;
    chosen: string | null;
    pick: (reference: string) => void;
}) {
    const shown = matching(tasks, query);
    const other = typed(query, list, tasks);
    return (
        <>
            {shown.length > 0 && (
                <ul className="max-h-96 divide-y divide-rule overflow-y-auto">
                    {shown.map((task) => (
                        <Row key={task.reference} task={task} chosen={task.reference === chosen} pick={pick} />
                    ))}
                </ul>
            )}
            {other && (
                <button
                    type="button"
                    onClick={() => pick(other)}
                    className="flex w-full items-center gap-3 border-t border-rule px-4 py-3 text-left text-sm first:border-t-0 hover:bg-tint/60"
                >
                    <Icon name="arrow" className="size-4 shrink-0 text-sign" />
                    <span className="min-w-0">
                        <span className="block font-medium">
                            Load <span className="font-mono break-all">{other}</span>
                        </span>
                        <span className="block text-xs text-muted">It isn’t among the open ones here.</span>
                    </span>
                </button>
            )}
            {shown.length === 0 && !other && (
                <p className="p-4 text-sm text-muted">
                    {tasks.length === 0
                        ? 'Nothing is open here. To load a finished one, type its number above.'
                        : 'Nothing here fits that. Try other words, or type a number.'}
                </p>
            )}
            {more && (
                <p className="border-t border-rule bg-paper px-4 py-2.5 text-xs text-muted">
                    Not all of them are listed here. To load another one, type its number.
                </p>
            )}
        </>
    );
}

function Row({ task, chosen, pick }: { task: OpenTask; chosen: boolean; pick: (reference: string) => void }) {
    const { reference, title, status, priority, assignee, taken, project, due, run } = task;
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
                    <span className="block text-sm font-medium break-words">{title}</span>
                    <span className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
                        <span className="font-mono">#{numberOf(reference)}</span>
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
