import { Link } from '@inertiajs/react';

import type { AgentRun } from '../../types';
import { Section } from '../Layout';
import { Icon } from '../icons';
import { groupOf } from '../progress';
import { LessonCard } from './Card';
import type { RunLessons, ToldLesson } from './types';

/** The lessons a run's agents were told, folded up: they are the same words on every run. */
export function ToldList({ told, says }: { told: ToldLesson[]; says: string }) {
    if (told.length === 0) return null;
    return (
        <details className="group rounded-xl border border-rule bg-white text-sm shadow-sm">
            <summary className="flex min-h-12 cursor-pointer list-none items-center gap-3 px-4 py-2.5 hover:text-sign">
                <span
                    aria-hidden="true"
                    className="flex size-8 shrink-0 items-center justify-center rounded-full bg-tint text-sign"
                >
                    <Icon name="lessons" />
                </span>
                <span className="min-w-0 flex-1 font-medium">{says}</span>
                <Icon name="arrow" className="size-4 shrink-0 rotate-90 text-muted group-open:-rotate-90" />
            </summary>
            <ol className="list-decimal space-y-1.5 border-t border-rule py-3 pr-4 pl-10">
                {told.map((lesson) => (
                    <li key={lesson.id} className="pl-1 break-words">
                        {lesson.text}
                        {lesson.path && <code className="ml-1.5 text-xs text-muted">{lesson.path}</code>}
                    </li>
                ))}
            </ol>
        </details>
    );
}

export const lessonsOf = (count: number) => (count === 1 ? '1 lesson' : `${count} lessons`);

/** What a run was told by the runs before it, and what it leaves for the ones after it. */
export function LessonsOnRun({ lessons, run }: { lessons: RunLessons; run: Pick<AgentRun, 'project_id' | 'status'> }) {
    const { told, left, refusal } = lessons;
    const undecided = ['in_progress', 'awaiting_approval'].includes(groupOf[run.status]) || run.status === 'approved';
    if (told.length + left.length === 0) return null;
    const open = left.some((lesson) => lesson.state === 'proposed');
    return (
        <Section
            title="Lessons"
            aside={
                <Link href={`/lessons?project=${run.project_id}`} className="text-sm text-sign hover:underline">
                    All lessons
                </Link>
            }
        >
            <div className="space-y-3">
                <ToldList told={told} says={`Its agent started with ${lessonsOf(told.length)} from earlier runs`} />
                {left.length > 0 && (
                    <>
                        <p className="flex items-start gap-2 text-sm">
                            <Icon name="helper" className="mt-0.5 size-4 shrink-0 text-sign" />
                            <span>
                                <span className="font-medium">
                                    It leaves {lessonsOf(left.length)} for the next agent.
                                </span>{' '}
                                <span className="text-muted">
                                    {!open
                                        ? 'All of them are decided about.'
                                        : refusal === null
                                          ? 'Keep what is true and useful: every later agent is told it.'
                                          : undecided
                                            ? 'You can keep them once this change is approved and delivered.'
                                            : 'This change didn’t stand, so nobody is told them.'}
                                </span>
                            </span>
                        </p>
                        <ul className="space-y-2">
                            {left.map((lesson) => (
                                <LessonCard key={lesson.id} lesson={lesson} refusal={refusal} here />
                            ))}
                        </ul>
                    </>
                )}
            </div>
        </Section>
    );
}
