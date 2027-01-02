import { router, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useId, useState } from 'react';

import { AgentPicker } from '../../pages/Runs/Create';
import { Icon } from '../icons';
import { ProjectName } from '../projects/Mark';
import { Attach } from './Attach';
import { MoreTicket, type MoreTickets } from './MoreTicket';
import type { Room } from './files';
import { changed, corrected, partsOf, starting, toggled } from './plan';
import { listed } from './scene';
import type { Corrections, Plan, PlannedTask, Question, Touched, Wish } from './types';

const card = 'rounded-xl border border-rule bg-white shadow-sm';

/**
 * The plan an agent made of a wish, for its person to correct with a press here and there: answers
 * to choose, tasks to take out, and pieces for later to take in. Then they say yes to it, or have
 * it made again.
 */
export function PlanToCorrect({
    wish,
    plan,
    projects,
    corrections,
    correct,
    mayDecide,
    ownComputer,
    claudeWaits,
    room,
    tickets,
}: {
    wish: Wish;
    plan: Plan;
    projects: Touched[];
    corrections: Corrections;
    correct: (changes: Partial<Corrections>) => void;
    mayDecide: boolean;
    /** The projects whose rules let people run Claude Code on their own computer. */
    ownComputer: number[];
    /** Why Tollgate can't start it for this person, who then opens it in a terminal. */
    claudeWaits: string | null;
    room: Room;
    tickets: MoreTickets;
}) {
    const { answers, without, added, note } = corrections;
    const parts = partsOf(plan, corrections);
    const idOf = (folder: string) => projects.find((project) => project.folder === folder)?.id;
    const nameOf = (folder: string) => projects.find((project) => project.folder === folder)?.name ?? folder;
    const answer = (index: number, text: string) =>
        correct({ answers: plan.questions.map((_, other) => (other === index ? text : (answers[other] ?? ''))) });
    return (
        <div className="space-y-8">
            <p className="max-w-3xl" dir="auto">
                {plan.first}
            </p>

            <fieldset disabled={!mayDecide} className="min-w-0 space-y-8">
                {plan.questions.length > 0 && (
                    <Group
                        title={plan.questions.length > 1 ? 'Only you can answer these' : 'Only you can answer this'}
                        says="The agent’s own choice is marked. Leave it where it is right."
                    >
                        <div className="grid gap-3 lg:grid-cols-2">
                            {plan.questions.map((question, index) => (
                                <Asks
                                    key={index}
                                    question={question}
                                    answer={answers[index] ?? ''}
                                    choose={(text) => answer(index, text)}
                                />
                            ))}
                        </div>
                    </Group>
                )}

                <Group
                    title={plan.tasks.length > 1 ? 'The tasks, in order' : 'The task'}
                    says="Each becomes a change of its own, which waits for your approval. Untick what you don’t want."
                >
                    <ol className="space-y-3">
                        {plan.tasks.map((task, index) => (
                            <Task
                                key={index}
                                task={task}
                                part={parts[index]}
                                project={<ProjectName id={idOf(task.project) ?? 0} name={nameOf(task.project)} />}
                                open={plan.tasks.length <= 3}
                                toggle={() => correct({ without: toggled(without, index + 1) })}
                            />
                        ))}
                    </ol>
                </Group>

                {plan.later.length > 0 && (
                    <Group title="Left for later" says="One press takes a piece in. It starts after the tasks above.">
                        <ul className="grid gap-3 sm:grid-cols-2">
                            {plan.later.map((piece, index) => {
                                const taken = added.includes(index + 1);
                                return (
                                    <li key={index}>
                                        <button
                                            type="button"
                                            aria-pressed={taken}
                                            onClick={() => correct({ added: toggled(added, index + 1) })}
                                            className={`flex h-full w-full items-start gap-3 rounded-xl border bg-white p-4 text-left text-sm shadow-sm ${
                                                taken
                                                    ? 'border-sign ring-2 ring-sign/20'
                                                    : 'border-rule hover:border-sign/50'
                                            }`}
                                        >
                                            <span
                                                className={`flex size-6 shrink-0 items-center justify-center rounded-full ${taken ? 'bg-sign text-white' : 'bg-tint text-sign'}`}
                                            >
                                                <Icon name={taken ? 'check' : 'plus'} className="size-3.5" />
                                            </span>
                                            <span className="min-w-0 flex-1" dir="auto">
                                                <span className="block font-medium break-words">{piece.title}</span>
                                                <span className="mt-0.5 block break-words text-muted">
                                                    {piece.what}
                                                </span>
                                                <span className="mt-2 flex flex-wrap items-center gap-2" dir="ltr">
                                                    <ProjectName
                                                        id={idOf(piece.project) ?? 0}
                                                        name={nameOf(piece.project)}
                                                    />
                                                    {taken && <span className="text-sign">Starts with this plan</span>}
                                                </span>
                                            </span>
                                        </button>
                                    </li>
                                );
                            })}
                        </ul>
                    </Group>
                )}
            </fieldset>

            <Aside plan={plan} nameOf={nameOf} />

            {mayDecide ? (
                <Decide
                    wish={wish}
                    plan={plan}
                    projects={projects}
                    corrections={corrections}
                    note={note ?? ''}
                    write={(note) => correct({ note })}
                    ownComputer={ownComputer}
                    claudeWaits={claudeWaits}
                    room={room}
                    tickets={tickets}
                />
            ) : (
                <p className={`${card} p-5 text-sm text-muted`}>
                    Someone whose role lets them start runs can correct this plan and say yes to it.
                </p>
            )}
        </div>
    );
}

function Group({ title, says, children }: { title: string; says: string; children: ReactNode }) {
    return (
        <section>
            <h2 className="text-lg font-semibold">{title}</h2>
            <p className="mt-0.5 mb-3 text-sm text-muted">{says}</p>
            {children}
        </section>
    );
}

/** A question with answers to choose from, and room for one in their own words. */
function Asks({ question, answer, choose }: { question: Question; answer: string; choose: (answer: string) => void }) {
    const [own, setOwn] = useState(answer !== '' && !question.answers.includes(answer));
    const name = useId();
    const pick = (text: string) => {
        setOwn(false);
        choose(text);
    };
    const row =
        'flex min-h-10 cursor-pointer items-center gap-2.5 rounded-lg border px-3 py-1.5 text-sm has-checked:border-sign has-checked:bg-tint has-focus-visible:outline-3 has-focus-visible:outline-offset-2 has-focus-visible:outline-amber border-rule hover:border-sign/50';
    return (
        <fieldset className={`${card} min-w-0 p-4`}>
            <legend className="contents">
                <span className="block font-medium break-words" dir="auto">
                    {question.question}
                </span>
            </legend>
            {question.why && (
                <p className="mt-1 text-sm break-words text-muted" dir="auto">
                    {question.why}
                </p>
            )}
            <div className="mt-3 space-y-2">
                {question.answers.map((text, index) => (
                    <label key={text} className={row}>
                        <input
                            type="radio"
                            name={name}
                            // The agent's own holds as long as nothing else is said.
                            checked={!own && (index === 0 ? answer === '' || answer === text : answer === text)}
                            onChange={() => pick(index === 0 ? '' : text)}
                            className="shrink-0 outline-none"
                        />
                        <span className="min-w-0 flex-1 break-words" dir="auto">
                            {text}
                        </span>
                        {index === 0 && <span className="shrink-0 text-xs text-muted">The agent’s choice</span>}
                    </label>
                ))}
                <label className={row}>
                    <input
                        type="radio"
                        name={name}
                        checked={own}
                        onChange={() => {
                            setOwn(true);
                            choose('');
                        }}
                        className="shrink-0 outline-none"
                    />
                    <span>Something else</span>
                </label>
                {own && (
                    <input
                        // It is there because they chose to write.
                        autoFocus={answer === ''}
                        value={answer}
                        onChange={(event) => choose(event.target.value)}
                        maxLength={300}
                        dir="auto"
                        aria-label={`Your answer: ${question.question}`}
                        placeholder="In your own words"
                        className="w-full rounded-lg border border-rule px-3 py-2 text-sm"
                    />
                )}
            </div>
        </fieldset>
    );
}

function Task({
    task,
    part,
    project,
    open,
    toggle,
}: {
    task: PlannedTask;
    /** What it will be once the plan starts. Null when it is out. */
    part: ReturnType<typeof partsOf>[number];
    project: ReactNode;
    open: boolean;
    toggle: () => void;
}) {
    const lists = [task.done_when, task.keep, task.builds_on].filter((list) => list.length > 0);
    return (
        <li className={`${card} p-4 sm:p-5 ${part ? '' : 'bg-white/60 shadow-none'}`}>
            <div className="flex items-start gap-3">
                <span
                    aria-hidden="true"
                    className={`flex size-8 shrink-0 items-center justify-center rounded-full text-sm font-semibold ${part ? 'bg-sign text-white' : 'border-2 border-rule text-muted'}`}
                >
                    {part?.number ?? ''}
                </span>
                <div className="min-w-0 flex-1">
                    <h3 className={`font-semibold break-words ${part ? '' : 'text-muted line-through'}`} dir="auto">
                        {task.title}
                    </h3>
                    <p className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted">
                        {project}
                        {part
                            ? part.after.length > 0
                                ? `Starts once ${part.after.length > 1 ? 'tasks' : 'task'} ${listed(part.after)} ${part.after.length > 1 ? 'are' : 'is'} merged`
                                : 'Starts at once'
                            : 'Left out'}
                    </p>
                </div>
                <label className="flex min-h-10 shrink-0 cursor-pointer items-center gap-2 text-sm">
                    <input type="checkbox" checked={part !== null} onChange={toggle} className="size-4" />
                    <span>
                        Include<span className="sr-only"> {task.title}</span>
                    </span>
                </label>
            </div>
            {part && (
                <div className="mt-3 sm:pl-11">
                    <p className="max-w-3xl text-sm break-words whitespace-pre-wrap" dir="auto">
                        {task.what}
                    </p>
                    {lists.length > 0 && (
                        <details open={open} className="mt-3 text-sm">
                            <summary className="cursor-pointer font-medium text-sign">How it is done right</summary>
                            <div className="mt-3 grid gap-x-8 gap-y-4 lg:grid-cols-2">
                                <Lines title="It is done when" lines={task.done_when} icon="check" />
                                <Lines title="It must not break" lines={task.keep} icon="guard" />
                                {task.builds_on.length > 0 && (
                                    <div className="min-w-0 lg:col-span-2">
                                        <h4 className="mb-1.5 font-medium">It builds on</h4>
                                        <ul className="space-y-1.5">
                                            {task.builds_on.map(({ what, path, line }, index) => (
                                                <li key={index} className="min-w-0 break-words" dir="auto">
                                                    {what}{' '}
                                                    <code
                                                        dir="ltr"
                                                        className="inline-block max-w-full truncate rounded bg-paper px-1.5 align-bottom font-mono text-xs leading-5 text-muted"
                                                        title={path}
                                                    >
                                                        {path}
                                                        {line !== null && `:${line}`}
                                                    </code>
                                                </li>
                                            ))}
                                        </ul>
                                    </div>
                                )}
                            </div>
                        </details>
                    )}
                </div>
            )}
        </li>
    );
}

function Lines({ title, lines, icon }: { title: string; lines: string[]; icon: 'check' | 'guard' }) {
    if (lines.length === 0) return null;
    return (
        <div className="min-w-0">
            <h4 className="mb-1.5 font-medium">{title}</h4>
            <ul className="space-y-1.5">
                {lines.map((line, index) => (
                    <li key={index} className="flex items-start gap-2">
                        <Icon name={icon} className="mt-0.5 size-4 shrink-0 text-sign" />
                        <span className="min-w-0 break-words" dir="auto">
                            {line}
                        </span>
                    </li>
                ))}
            </ul>
        </div>
    );
}

/** What no agent does: the projects nothing changes in, and what is left for a person. */
function Aside({ plan, nameOf }: { plan: Plan; nameOf: (folder: string) => string }) {
    const { unchanged, by_hand: byHand } = plan;
    if (unchanged.length + byHand.length === 0) return null;
    return (
        <div className="grid gap-x-8 gap-y-6 text-sm sm:grid-cols-2">
            <ByHand steps={byHand} />
            {unchanged.length > 0 && (
                <section>
                    <h2 className="mb-2 font-semibold">Nothing changes in</h2>
                    <ul className="space-y-2">
                        {unchanged.map(({ project, why }) => (
                            <li key={project} className="break-words" dir="auto">
                                <span className="font-medium">{nameOf(project)}:</span> {why}
                            </li>
                        ))}
                    </ul>
                </section>
            )}
        </div>
    );
}

/** What a person has to do beside the tasks. */
export function ByHand({ steps }: { steps: string[] }) {
    if (steps.length === 0) return null;
    return (
        <section>
            <h2 className="mb-2 font-semibold">A person has to do this</h2>
            <ul className="space-y-2">
                {steps.map((step, index) => (
                    <li key={index} className="flex items-start gap-2">
                        <Icon name="people" className="mt-0.5 size-4 shrink-0 text-muted" />
                        <span className="min-w-0 break-words" dir="auto">
                            {step}
                        </span>
                    </li>
                ))}
            </ul>
        </section>
    );
}

/** The yes to the plan, or what the agent should know to make a better one. */
function Decide({
    wish,
    plan,
    projects,
    corrections,
    note,
    write,
    ownComputer,
    claudeWaits,
    room,
    tickets,
}: {
    wish: Wish;
    plan: Plan;
    projects: Touched[];
    corrections: Corrections;
    note: string;
    write: (note: string) => void;
    ownComputer: number[];
    claudeWaits: string | null;
    room: Room;
    tickets: MoreTickets;
}) {
    const { errors } = usePage().props;
    const [files, setFiles] = useState<File[]>([]);
    const ticket = tickets.loaded?.ticket ?? null;
    const more = files.length > 0 || ticket !== null;
    const [working, setWorking] = useState(false);
    const count = starting(plan, corrections);
    const touched = projects.filter(({ folder }) => changed(plan, corrections).includes(folder));
    const own = touched.length > 0 && touched.every(({ id }) => ownComputer.includes(id));
    const command = touched.length > 0 && touched.every((project) => project.command);
    const visit = {
        preserveScroll: 'errors' as const,
        onStart: () => setWorking(true),
        onFinish: () => setWorking(false),
    };
    const start = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        const agent = new FormData(event.currentTarget).get('agent');
        router.post(`/wishes/${wish.id}/start`, { ...corrections, plan: plan.digest, note, agent }, visit);
    };
    const again = () =>
        router.post(
            `/wishes/${wish.id}/plan`,
            {
                ...corrections,
                plan: plan.digest,
                note,
                files,
                ...(ticket && {
                    ticket_project_id: tickets.from.project_id,
                    ticket_provider: ticket.provider,
                    ticket_reference: ticket.reference,
                    ticket_digest: ticket.digest,
                }),
            },
            visit,
        );
    const left = { files: room.files - wish.files.length, bytes: room.bytes - sizeOf(wish) };
    return (
        <form onSubmit={start} className={`${card} overflow-hidden`}>
            <div className="grid gap-5 p-4 sm:p-5">
                <div>
                    <label htmlFor="note" className="mb-1 block font-medium">
                        What is wrong or missing?
                    </label>
                    <textarea
                        id="note"
                        value={note}
                        onChange={(event) => write(event.target.value)}
                        maxLength={4000}
                        rows={3}
                        dir="auto"
                        placeholder="In your own words"
                        className="w-full rounded-lg border border-rule p-3 text-sm"
                    />
                    <div className="mt-2">
                        <Attach files={files} onChange={setFiles} room={left} error={errors.files} />
                    </div>
                    <MoreTicket wish={wish} {...tickets} error={errors.ticket_reference} />
                    <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2">
                        <button
                            type="button"
                            onClick={again}
                            disabled={working || !(corrected({ ...corrections, note }) || more)}
                            className="flex min-h-11 items-center gap-2 rounded-lg border border-sign px-4 text-sm font-medium text-sign hover:bg-tint disabled:border-rule disabled:text-muted disabled:hover:bg-transparent"
                        >
                            <Icon name="retry" />
                            Plan again with this
                        </button>
                        <p className="min-w-0 flex-1 basis-60 text-sm text-muted">
                            For when the tasks should be cut differently, or the agent needs a file or a ticket to get
                            them right.
                        </p>
                    </div>
                </div>
                <fieldset className="min-w-0 border-t border-rule pt-5">
                    <legend className="contents">
                        <span className="mb-2 block font-medium">Who writes the changes</span>
                    </legend>
                    <AgentPicker key={`${own}-${command}`} ownComputer={own} command={command}>
                        <p className="mt-2 flex items-start gap-2 rounded-xl bg-paper p-3 text-sm">
                            <Icon
                                name={claudeWaits === null ? 'runs' : 'terminal'}
                                className="mt-0.5 size-4 shrink-0 text-sign"
                            />
                            <span className="min-w-0 break-words">
                                {claudeWaits === null
                                    ? 'It starts with each task by itself, on your own Claude plan. You can close the page.'
                                    : `You open it in a terminal for each task. ${claudeWaits}`}
                            </span>
                        </p>
                    </AgentPicker>
                    {errors.agent && <p className="mt-2 text-sm text-stop">{errors.agent}</p>}
                </fieldset>
            </div>
            <div className="flex flex-wrap items-center gap-x-4 gap-y-3 border-t border-rule bg-paper/60 p-4 sm:px-5">
                <button
                    type="submit"
                    disabled={working || count === 0}
                    className="flex min-h-11 items-center gap-2 rounded-lg bg-sign px-5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                >
                    <Icon name="check" />
                    {count === 1 ? 'Yes, start this task' : `Yes, start these ${count} tasks`}
                </button>
                <p className="min-w-0 flex-1 basis-64 text-sm text-muted">
                    {count === 0
                        ? 'Every task is left out. Tick at least one.'
                        : more
                          ? 'What you added goes along only when you plan again.'
                          : 'Your answers and your note go along with each of them. You still approve every change.'}
                </p>
                {errors.plan && (
                    <p role="alert" className="basis-full text-sm text-stop">
                        {errors.plan}
                    </p>
                )}
            </div>
        </form>
    );
}

const sizeOf = (wish: Wish) => wish.files.reduce((sum, file) => sum + file.bytes, 0);
