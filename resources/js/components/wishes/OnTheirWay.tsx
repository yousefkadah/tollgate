import { Link, router } from '@inertiajs/react';

import { Icon } from '../icons';
import { StepStrip } from '../progress';
import { ProjectName } from '../projects/Mark';
import { placeOf, saysOf } from './scene';
import type { Going } from './types';

const marks: Record<'done' | 'you' | 'bad' | 'plain' | 'out', string> = {
    done: 'bg-sign text-white',
    you: 'bg-amber text-ink',
    bad: 'bg-stop text-white',
    plain: 'border-2 border-live bg-white text-live-deep',
    out: 'border-2 border-rule bg-white text-muted',
};

/** The tasks of a wish once someone said yes, each with where it is and what its person can do about it. */
export function OnTheirWay({ tasks, mayDecide }: { tasks: Going[]; mayDecide: boolean }) {
    return (
        <ol className="space-y-3">
            {tasks.map((task) => (
                <Task key={task.id} task={task} tasks={tasks} mayDecide={mayDecide} />
            ))}
        </ol>
    );
}

function Task({ task, tasks, mayDecide }: { task: Going; tasks: Going[]; mayDecide: boolean }) {
    const { id, number, project, title, far, run, problem } = task;
    const tone = placeOf(task)?.tone;
    const mark = far === 'merged' ? 'done' : far === 'left_out' || far === 'waits' ? 'out' : (tone ?? 'plain');
    const stuck = far === 'problem' || far === 'stopped';
    const why = far === 'problem' ? problem : far === 'stopped' ? run?.failure : null;
    return (
        <li className="rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5">
            <div className="flex flex-wrap items-start gap-3">
                <span
                    aria-hidden="true"
                    className={`flex size-8 shrink-0 items-center justify-center rounded-full text-sm font-semibold ${marks[mark]}`}
                >
                    {far === 'merged' ? <Icon name="check" className="size-4" /> : number}
                </span>
                <div className="min-w-0 flex-1 basis-60">
                    <h3
                        className={`font-semibold break-words ${far === 'left_out' ? 'text-muted line-through' : ''}`}
                        dir="auto"
                    >
                        <span className="sr-only">Task {number}: </span>
                        {title}
                    </h3>
                    <p className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted">
                        <ProjectName id={project} />
                        <span className={tone === 'you' ? 'font-medium text-ink' : ''}>{saysOf(task, tasks)}</span>
                    </p>
                    {run && far !== 'left_out' && (
                        <div className="mt-2">
                            <StepStrip steps={run.steps} />
                        </div>
                    )}
                    {why && <p className="mt-2 text-sm break-words">{why}</p>}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                    {run && (
                        <Link
                            href={`/runs/${run.id}`}
                            className={`flex min-h-10 items-center gap-1.5 rounded-lg px-4 text-sm font-medium ${
                                tone === 'you'
                                    ? 'bg-sign text-white hover:bg-sign-deep'
                                    : 'border border-rule hover:bg-paper'
                            }`}
                        >
                            {leadsTo(task)}
                            <Icon name="arrow" className="size-4" />
                        </Link>
                    )}
                    {mayDecide && stuck && (
                        <>
                            {far === 'problem' ? (
                                <button
                                    type="button"
                                    onClick={() => router.put(`/wish-tasks/${id}`, {}, { preserveScroll: true })}
                                    className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep"
                                >
                                    <Icon name="retry" className="size-4" />
                                    Start it again
                                </button>
                            ) : (
                                run && (
                                    <Link
                                        href={`/runs/create?project_id=${project}&again=${run.id}`}
                                        className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep"
                                    >
                                        <Icon name="retry" className="size-4" />
                                        Try it again
                                    </Link>
                                )
                            )}
                            <button
                                type="button"
                                onClick={() => router.delete(`/wish-tasks/${id}`, { preserveScroll: true })}
                                className="min-h-10 rounded-lg px-3 text-sm font-medium text-muted hover:bg-paper hover:text-ink"
                            >
                                Go on without it
                            </button>
                        </>
                    )}
                </div>
            </div>
            <details className="mt-3 text-sm sm:pl-11">
                <summary className="cursor-pointer text-sign">What its agent is told</summary>
                <pre
                    className="mt-2 max-h-96 overflow-y-auto rounded-lg bg-paper p-3 font-sans break-words whitespace-pre-wrap"
                    dir="auto"
                >
                    {task.task}
                </pre>
            </details>
        </li>
    );
}

/** What the link to the run of a task says: what there is to do there, or to see. */
function leadsTo({ far, run }: Going): string {
    if (far === 'merged' || far === 'stopped' || far === 'left_out') return 'See the run';
    if (run?.status === 'awaiting_approval') return 'Review the change';
    if (run?.status === 'awaiting_plan') return 'Read the plan';
    if (run?.status === 'delivered') return 'See what is left';
    return run?.left_alone ? 'Start Claude Code' : 'Watch it';
}
