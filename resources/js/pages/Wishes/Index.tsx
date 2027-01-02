import { Link, usePoll } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import Layout from '../../components/Layout';
import { Icon } from '../../components/icons';
import { ago } from '../../components/progress';
import { ProjectName } from '../../components/projects/Mark';
import { Elsewhere } from '../../components/projects/Switcher';
import { Example } from '../../components/wishes/Example';
import { begun } from '../../components/wishes/begun';
import { type ForNew, NewWish } from '../../components/wishes/NewWish';
import type { Far, State } from '../../components/wishes/types';

/** A wish on the list. */
export interface Listed {
    id: number;
    title: string;
    state: State;
    questions: number;
    /** How many tasks are planned, or were started. */
    tasks: number;
    going: Far[];
    projects: number[];
    at: string;
}

const REFRESH_MS = 5000;

type Given = Omit<ForNew, 'ticket' | 'words' | 'ticketError'> & {
    wishes: Listed[];
    /** The ticket the address names, and what it says, or why it can't be read. */
    loaded: { ticket: ForNew['ticket']; words: string | null; error: string | null } | null;
};

export default function Index({ wishes, loaded, ...given }: Given) {
    const [writes, setWrites] = useState(() => wishes.length === 0 || given.from.provider !== null || begun() !== null);
    const [plays, setPlays] = useState(wishes.length === 0);
    const live = wishes.some(({ state }) => state === 'reading' || state === 'going');
    const { start, stop } = usePoll(REFRESH_MS, { only: ['wishes', 'choice'] }, { autoStart: false });
    useEffect(() => {
        if (live) start();
        else stop();
        return stop;
    }, [live, start, stop]);
    return (
        <Layout title="Wishes">
            <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
                <div className="min-w-0 flex-1 basis-80">
                    <h1 className="text-2xl font-semibold">From a wish to tasks</h1>
                    <p className="mt-1 max-w-2xl text-sm text-muted">
                        Write down what someone wishes for. An agent reads your projects and plans a task for each one
                        that has to change. You correct the plan, say yes, and the tasks start in the right order.
                    </p>
                </div>
                <div className="flex flex-wrap gap-2">
                    {!plays && (
                        <button
                            type="button"
                            onClick={() => setPlays(true)}
                            className="flex min-h-10 items-center gap-1.5 rounded-md border border-rule bg-white px-4 text-sm font-medium shadow-sm hover:border-sign hover:text-sign"
                        >
                            <Icon name="runs" />
                            Try an example
                        </button>
                    )}
                    {!writes && (
                        <button
                            type="button"
                            onClick={() => setWrites(true)}
                            className="flex min-h-10 items-center gap-1.5 rounded-md bg-sign px-4 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                        >
                            <Icon name="plus" />
                            New wish
                        </button>
                    )}
                </div>
            </div>
            <Elsewhere />
            {writes && (
                <div className="mb-8">
                    <NewWish
                        {...given}
                        ticket={loaded?.ticket ?? null}
                        words={loaded?.words ?? null}
                        ticketError={loaded?.error ?? null}
                    />
                </div>
            )}
            {plays && (
                <div className="mb-8">
                    <Example />
                </div>
            )}
            {wishes.length > 0 && (
                <ul className="divide-y divide-rule overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
                    {wishes.map((wish) => (
                        <li key={wish.id}>
                            <Link
                                href={`/wishes/${wish.id}`}
                                className="flex flex-wrap items-center gap-3 px-4 py-3 hover:bg-paper/60 sm:flex-nowrap"
                            >
                                <span className="min-w-0 flex-auto basis-full sm:basis-0">
                                    <span className="line-clamp-2 font-medium break-words" dir="auto">
                                        {wish.title}
                                    </span>
                                    <span className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted">
                                        {wish.projects.map((id) => (
                                            <ProjectName key={id} id={id} />
                                        ))}
                                        <span>{ago(wish.at)}</span>
                                    </span>
                                </span>
                                <Standing wish={wish} />
                                <Icon name="arrow" className="ml-auto size-4 shrink-0 text-sign" />
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </Layout>
    );
}

const looks: Record<State, string> = {
    reading: 'bg-live/15 text-live-deep',
    plan: 'bg-amber text-ink',
    problem: 'bg-stop/10 text-stop',
    going: 'bg-live/15 text-live-deep',
    done: 'bg-good/60 text-ink',
};

const counted = (count: number, one: string) => `${count} ${one}${count === 1 ? '' : 's'}`;

/** Where a wish on the list stands, in a few words. */
export function standing({ state, questions, tasks, going }: Listed): string {
    switch (state) {
        case 'reading':
            return 'An agent reads';
        case 'plan':
            return questions > 0
                ? `${counted(tasks, 'task')} and ${counted(questions, 'question')} for you`
                : `${counted(tasks, 'task')} for you to read`;
        case 'problem':
            return 'No plan came of it';
        case 'going': {
            const wanted = going.filter((far) => far !== 'left_out');
            if (wanted.some((far) => far === 'stopped' || far === 'problem')) return 'A task stopped';
            return `${wanted.filter((far) => far === 'merged').length} of ${counted(wanted.length, 'task')} merged`;
        }
        case 'done':
            return 'Done';
    }
}

function Standing({ wish }: { wish: Listed }) {
    return (
        <span className={`shrink-0 rounded-lg px-2.5 py-1 text-xs font-medium ${looks[wish.state]}`}>
            {standing(wish)}
        </span>
    );
}
