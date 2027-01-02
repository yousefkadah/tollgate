import { Link, router, usePage, usePoll } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import Layout from '../../components/Layout';
import { Said } from '../../components/Said';
import { Icon } from '../../components/icons';
import { Logo } from '../../components/logos';
import { lasting } from '../../components/map/LoopScene';
import { AtWork } from '../../components/ownComputer/AtWork';
import { ago } from '../../components/progress';
import { ProjectName } from '../../components/projects/Mark';
import { OnTheirWay } from '../../components/wishes/OnTheirWay';
import { ByHand, PlanToCorrect } from '../../components/wishes/PlanToCorrect';
import { WishRoad } from '../../components/wishes/WishRoad';
import { inWords } from '../../components/wishes/files';
import { useCorrections } from '../../components/wishes/kept';
import { starting } from '../../components/wishes/plan';
import { happens, sceneOf } from '../../components/wishes/scene';
import type { Corrections, Going, NamedTicket, Plan, Touched, Wish } from '../../components/wishes/types';
import type { MoreTickets } from '../../components/wishes/MoreTicket';

interface Props {
    wish: Wish;
    projects: Touched[];
    plan: Plan | null;
    tasks: Going[];
    /** Whether this person may correct the plan and say yes to it. */
    mayDecide: boolean;
    ownComputer: number[];
    claudeWaits: string | null;
    mostFiles: number;
    mostBytes: number;
    trackers: MoreTickets['trackers'];
    /** The projects whose tickets can be added. */
    ticketsOf: MoreTickets['projects'];
    from: MoreTickets['from'];
    loaded: MoreTickets['loaded'];
}

/** How often it looks again: while an agent reads, and while tasks are on their way. */
const READING_MS = 2000;
const GOING_MS = 4000;

export default function Show(given: Props) {
    const { wish, projects, plan, tasks, mayDecide } = given;
    const { state } = wish;
    const { errors } = usePage().props;
    const refused = errors.task ?? (state === 'plan' ? undefined : errors.plan);
    const [corrections, correct] = useCorrections(wish, tasks.length > 0);
    const shown = state === 'reading' ? null : plan;
    const scene = sceneOf(wish, projects, shown, tasks, corrections.without, corrections.added);
    return (
        <Layout title={wish.title}>
            {state === 'reading' && <Live every={READING_MS} />}
            {state === 'going' && <Live every={GOING_MS} />}
            <p className="text-sm text-muted">
                <Link href="/wishes" className="hover:underline">
                    Wishes
                </Link>{' '}
                / {wish.id}
            </p>
            <h1 className="mt-1 max-w-4xl text-2xl font-semibold break-words" dir="auto">
                {wish.title}
            </h1>
            <AboutIt wish={wish} projects={projects} />

            <figure className="mb-8 overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
                <div className="px-2 pt-2 sm:px-4">
                    <WishRoad scene={scene} />
                </div>
                <figcaption className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-rule px-4 py-3 text-sm sm:px-5">
                    <p aria-live="polite" className="min-w-0 flex-1 basis-64">
                        {now(wish, shown, tasks, corrections)}
                    </p>
                    {state === 'reading' && <span className="text-muted">{lasting(wish.asked_at)}</span>}
                    {state === 'reading' && mayDecide && (
                        <button
                            type="button"
                            disabled={wish.stopping}
                            onClick={() => router.delete(`/wishes/${wish.id}/plan`, { preserveScroll: true })}
                            className="flex min-h-10 items-center gap-1.5 rounded-lg border border-rule px-3 hover:bg-paper disabled:opacity-60"
                        >
                            <Icon name="stop" />
                            {wish.stopping ? 'It stops now' : 'Stop'}
                        </button>
                    )}
                    {state === 'going' && mayDecide && tasks.some(({ far }) => far === 'waits') && (
                        <Sure
                            says="Don’t start the rest"
                            asks="The tasks that wait won’t start."
                            yes="Leave them out"
                            act={() => router.delete(`/wishes/${wish.id}/start`, { preserveScroll: true })}
                        />
                    )}
                </figcaption>
                {state === 'reading' && wish.agents.length > 0 && !wish.stopping && <AtWork agents={wish.agents} />}
                {state === 'reading' && wish.run !== null && (
                    <p className="border-t border-rule px-4 py-3 text-sm sm:px-5">
                        <Link href={`/runs/${wish.run}`} className="text-sign underline-offset-2 hover:underline">
                            Watch it in run {wish.run}
                        </Link>
                    </p>
                )}
            </figure>

            {refused && <Refused why={refused} />}
            {wish.problem && state !== 'reading' && <Problem wish={wish} mayDecide={mayDecide} />}
            {shown && shown.missing.length > 0 && tasks.length === 0 && <Missing what={shown.missing} />}
            {shown && state === 'plan' && (
                <PlanToCorrect
                    key={wish.asked_at}
                    wish={wish}
                    plan={shown}
                    projects={projects}
                    corrections={corrections}
                    correct={correct}
                    mayDecide={mayDecide}
                    ownComputer={given.ownComputer}
                    claudeWaits={given.claudeWaits}
                    room={{ files: given.mostFiles, bytes: given.mostBytes }}
                    tickets={{
                        trackers: given.trackers,
                        projects: given.ticketsOf,
                        from: given.from,
                        loaded: given.loaded,
                    }}
                />
            )}
            {tasks.length > 0 && (
                <>
                    <OnTheirWay tasks={tasks} mayDecide={mayDecide} />
                    {shown && (
                        <div className="mt-8 grid gap-x-8 gap-y-6 text-sm sm:grid-cols-2">
                            <ByHand steps={shown.by_hand} />
                            <Decided plan={shown} chosen={wish.chosen} />
                        </div>
                    )}
                </>
            )}
            {mayDecide && (state === 'plan' || state === 'problem') && (
                <p className="mt-8 flex justify-end text-sm">
                    <Sure
                        says="Remove this wish"
                        asks="Its plan and its files are deleted for good."
                        yes="Remove it"
                        act={() => router.delete(`/wishes/${wish.id}`)}
                    />
                </p>
            )}
        </Layout>
    );
}

function Live({ every }: { every: number }) {
    usePoll(every, { only: ['wish', 'plan', 'tasks', 'projects', 'choice'] });
    return null;
}

const counted = (count: number, one: string) => `${count} ${one}${count === 1 ? '' : 's'}`;

/** What happens now, in a sentence or two. */
function now(wish: Wish, plan: Plan | null, tasks: Going[], corrections: Corrections): string {
    if (tasks.length > 0) return happens(tasks);
    if (wish.state === 'reading') {
        if (wish.stopping) return 'It stops now.';
        const what = wish.again ? 'An agent plans again with what you corrected' : 'An agent reads your projects';
        return `${what}. It can’t change anything. You can close this page, and the plan waits for you here.`;
    }
    if (plan === null) return 'There is no plan yet.';
    const { questions } = plan;
    const count = starting(plan, corrections);
    const tasked = count === 1 ? 'One task' : `${count} tasks`;
    const waits = questions.length > 0 ? `${tasked} and ${counted(questions.length, 'question')} wait` : tasked;
    const verb = questions.length > 0 ? '' : count === 1 ? ' waits' : ' wait';
    return `${waits}${verb} for you. Nothing starts before your yes.`;
}

/** Who wished for it and when, where its words come from, and what came with them. */
function AboutIt({ wish, projects }: { wish: Wish; projects: Touched[] }) {
    const { by, asked_at: at, ticket, files, words } = wish;
    return (
        <div className="mt-2 mb-6 text-sm">
            <p className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-muted">
                {projects.map(({ id, name }) => (
                    <ProjectName key={id} id={id} name={name} />
                ))}
                <span>
                    {by}, {ago(at)}
                </span>
                {[ticket, ...files.map((file) => file.ticket)].map(
                    (one) => one && <FromTicket key={`${one.provider} ${one.reference}`} ticket={one} />,
                )}
            </p>
            <details className="mt-2">
                <summary className="cursor-pointer text-sign">
                    The wish as it was written
                    {files.length > 0 && `, with ${files.length === 1 ? 'a file' : `${files.length} files`}`}
                </summary>
                <div className="mt-2 max-w-3xl rounded-xl border border-rule bg-white p-4">
                    <p className="break-words whitespace-pre-wrap" dir="auto">
                        {words}
                    </p>
                    {files.length > 0 && (
                        <ul className="mt-3 flex flex-wrap gap-2" aria-label="Its files">
                            {files.map(({ name, bytes }) => (
                                <li
                                    key={name}
                                    className="flex max-w-full items-center gap-2 rounded-lg bg-paper px-3 py-1"
                                >
                                    <span className="min-w-0 truncate" dir="auto">
                                        {name}
                                    </span>
                                    <span className="shrink-0 text-muted">{inWords(bytes)}</span>
                                </li>
                            ))}
                        </ul>
                    )}
                </div>
            </details>
        </div>
    );
}

function FromTicket({ ticket: { provider, reference, url } }: { ticket: NamedTicket }) {
    return (
        <a href={url} target="_blank" rel="noreferrer" className="flex items-center gap-1.5 text-sign hover:underline">
            <Logo service={provider} name="" bare size="size-4" />
            {reference}
        </a>
    );
}

/** Why a press did nothing. The button may be far below, so this comes into view. */
function Refused({ why }: { why: string }) {
    const said = useRef<HTMLParagraphElement>(null);
    useEffect(() => said.current?.scrollIntoView({ block: 'center' }), [why]);
    return (
        <p
            ref={said}
            role="alert"
            className="mb-6 rounded-lg border border-stop/40 bg-white px-4 py-3 text-sm text-stop"
        >
            {why}
        </p>
    );
}

/** Why there is no new plan, and a way to try once more. */
function Problem({ wish, mayDecide }: { wish: Wish; mayDecide: boolean }) {
    return (
        <section className="mb-8 rounded-xl border border-stop/40 bg-white p-4 shadow-sm sm:p-5">
            <h2 className="flex items-start gap-2 font-semibold">
                <Icon name="warning" className="mt-0.5 size-5 shrink-0 text-stop" />
                {wish.state === 'plan'
                    ? 'No better plan came of it. This is the one from before.'
                    : 'No plan came of it'}
            </h2>
            <p className="mt-2 text-sm break-words">{wish.problem}</p>
            {wish.said && (
                <details className="mt-3 text-sm">
                    <summary className="cursor-pointer text-sign">What the agent said last</summary>
                    <div className="mt-2 max-h-60 overflow-y-auto rounded-lg bg-paper px-3 py-2">
                        <Said text={wish.said} />
                    </div>
                </details>
            )}
            {mayDecide && wish.state === 'problem' && (
                <button
                    type="button"
                    onClick={() => router.post(`/wishes/${wish.id}/plan`, {}, { preserveScroll: true })}
                    className="mt-4 flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep"
                >
                    <Icon name="retry" />
                    Read my projects again
                </button>
            )}
        </section>
    );
}

/** What the wish speaks of and nobody gave the agent. */
function Missing({ what }: { what: string[] }) {
    return (
        <section className="mb-8 rounded-xl border-2 border-amber bg-white p-4 shadow-sm sm:p-5">
            <h2 className="flex items-start gap-2 font-semibold">
                <Icon name="warning" className="mt-0.5 size-5 shrink-0" />
                The agent didn’t get everything the wish speaks of
            </h2>
            <ul className="mt-2 space-y-1 text-sm">
                {what.map((one, index) => (
                    <li key={index} className="break-words" dir="auto">
                        {one}
                    </li>
                ))}
            </ul>
            <p className="mt-2 text-sm">
                So it guessed.{' '}
                <a href="#note" className="font-medium text-sign underline underline-offset-2">
                    Attach it below
                </a>{' '}
                and press “Plan again with this”.
            </p>
        </section>
    );
}

/** The answers and the note that went along with the tasks. */
function Decided({ plan, chosen }: { plan: Plan; chosen: Corrections | null }) {
    const { questions } = plan;
    const note = chosen?.note;
    if (questions.length === 0 && !note) return null;
    return (
        <section>
            <h2 className="mb-2 font-semibold">What was decided</h2>
            <dl className="space-y-2">
                {questions.map(({ question, answers }, index) => (
                    <div key={index}>
                        <dt className="break-words text-muted" dir="auto">
                            {question}
                        </dt>
                        <dd className="break-words" dir="auto">
                            {chosen?.answers[index]?.trim() || answers[0]}
                        </dd>
                    </div>
                ))}
                {note && (
                    <div>
                        <dt className="text-muted">Also told to each agent</dt>
                        <dd className="break-words whitespace-pre-wrap" dir="auto">
                            {note}
                        </dd>
                    </div>
                )}
            </dl>
        </section>
    );
}

/** A button that asks once more before it does something that can't be taken back. */
function Sure({ says, asks, yes, act }: { says: string; asks: ReactNode; yes: string; act: () => void }) {
    const [asked, setAsked] = useState(false);
    const quiet = 'min-h-10 rounded-lg px-3 text-sm font-medium text-muted hover:bg-paper hover:text-ink';
    if (!asked) {
        return (
            <button type="button" onClick={() => setAsked(true)} className={quiet}>
                {says}
            </button>
        );
    }
    return (
        <span className="flex flex-wrap items-center gap-2" role="group" aria-label={says}>
            <span>{asks}</span>
            <button
                type="button"
                // Whoever pressed by keyboard goes on from here.
                autoFocus
                onClick={act}
                className="min-h-10 rounded-lg border border-stop px-3 text-sm font-medium text-stop hover:bg-stop hover:text-white"
            >
                {yes}
            </button>
            <button type="button" onClick={() => setAsked(false)} className={quiet}>
                Keep
            </button>
        </span>
    );
}
