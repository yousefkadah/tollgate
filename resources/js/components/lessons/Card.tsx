import { Form, Link } from '@inertiajs/react';
import { useState } from 'react';

import type { RunStatus } from '../../types';
import { draftSent } from '../helper/store';
import { Icon } from '../icons';
import { ago, groupOf, groups } from '../progress';
import { ProjectName } from '../projects/Mark';
import type { Lesson } from './types';

const primary =
    'flex min-h-9 items-center gap-1.5 rounded-lg bg-sign px-3.5 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60';
const quiet =
    'flex min-h-9 items-center gap-1.5 rounded-lg border border-rule bg-white px-3 text-sm font-medium hover:border-sign hover:text-sign disabled:opacity-60';

const edges: Record<Lesson['state'], string> = {
    proposed: 'border-l-amber',
    kept: 'border-l-sign',
    dismissed: 'border-l-rule',
    retired: 'border-l-rule',
};

/** A lesson with where it came from, what became of it, and what this person may do about it. */
export function LessonCard({
    lesson,
    project = false,
    refusal = null,
    here = false,
}: {
    lesson: Lesson;
    /** Whether to say which project it is about. */
    project?: boolean;
    /** Why it can't be kept yet, or ever. */
    refusal?: string | null;
    /** Whether the page is about the run it came from. */
    here?: boolean;
}) {
    const [editing, setEditing] = useState(false);
    const doubted = lesson.state === 'kept' && lesson.doubts.length > 0;
    const away = lesson.state === 'dismissed' || lesson.state === 'retired';
    const decides = lesson.may_decide && (lesson.state !== 'proposed' || refusal === null);
    return (
        <li
            className={`rounded-xl border border-l-4 border-rule bg-white p-4 shadow-sm ${doubted ? 'border-l-amber' : edges[lesson.state]}`}
        >
            {editing ? (
                <LessonForm
                    action={`/lessons/${lesson.id}/keep`}
                    text={lesson.text}
                    path={lesson.path}
                    button={lesson.state === 'kept' ? 'Save' : 'Keep it'}
                    onDone={() => setEditing(false)}
                    onCancel={() => setEditing(false)}
                />
            ) : (
                <>
                    <p className={`break-words ${away ? 'text-muted' : ''}`}>{lesson.text}</p>
                    <p className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-xs text-muted">
                        {project && <ProjectName id={lesson.project_id} name={lesson.project} />}
                        {lesson.path && (
                            <span className="flex min-w-0 items-center gap-1 rounded bg-paper px-1.5 py-0.5 font-mono text-ink">
                                <Icon name="folder" className="size-3.5 shrink-0" />
                                <span className="truncate">{lesson.path}</span>
                            </span>
                        )}
                        <Origin lesson={lesson} here={here} />
                        {lesson.told.length > 0 && <ToldRuns told={lesson.told} />}
                    </p>
                </>
            )}
            {lesson.state === 'kept' && lesson.undone && (
                <p className="mt-3 flex items-start gap-2 rounded-lg bg-amber/15 px-3 py-2 text-sm">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    The change it came from was closed or reverted later. Read it again.
                </p>
            )}
            {doubted && (
                <ul className="mt-3 space-y-1.5 rounded-lg bg-amber/15 px-3 py-2 text-sm">
                    {lesson.doubts.map((doubt) => (
                        <li key={doubt.run} className="flex items-start gap-2">
                            <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                            <span className="min-w-0 break-words">
                                <Link href={`/runs/${doubt.run}`} className="font-medium text-sign hover:underline">
                                    Run #{doubt.run}
                                </Link>{' '}
                                said it no longer holds: {doubt.why}
                            </span>
                        </li>
                    ))}
                </ul>
            )}
            {decides && !editing && (
                <div className="mt-3 flex flex-wrap gap-2">
                    {lesson.state === 'proposed' && (
                        <>
                            <Decide action={`/lessons/${lesson.id}/keep`} icon="check" look={primary}>
                                Keep it
                            </Decide>
                            <button type="button" onClick={() => setEditing(true)} className={quiet}>
                                <Icon name="edit" />
                                Reword and keep
                            </button>
                            <Decide action={`/lessons/${lesson.id}`} away icon="close" look={quiet}>
                                Dismiss
                            </Decide>
                        </>
                    )}
                    {lesson.state === 'kept' && (
                        <>
                            {doubted && (
                                <Decide action={`/lessons/${lesson.id}/keep`} icon="check" look={quiet}>
                                    It still holds
                                </Decide>
                            )}
                            <button type="button" onClick={() => setEditing(true)} className={quiet}>
                                <Icon name="edit" />
                                Reword
                            </button>
                            <Decide action={`/lessons/${lesson.id}`} away icon="trash" look={quiet}>
                                Retire
                            </Decide>
                        </>
                    )}
                    {away && (
                        <Decide action={`/lessons/${lesson.id}/keep`} icon="retry" look={quiet}>
                            {lesson.state === 'retired' ? 'Bring it back' : 'Keep it after all'}
                        </Decide>
                    )}
                </div>
            )}
        </li>
    );
}

function Origin({ lesson, here }: { lesson: Lesson; here: boolean }) {
    return (
        <span className="flex min-w-0 flex-wrap items-center gap-x-2.5">
            {here ? null : lesson.from ? (
                <Link
                    href={`/runs/${lesson.from.run}`}
                    title={lesson.from.title}
                    className="flex min-w-0 items-center gap-1 text-sign hover:underline"
                >
                    <Icon name="runs" className="size-3.5 shrink-0" />
                    <span className="max-w-60 truncate">
                        Run #{lesson.from.run} · {lesson.from.title}
                    </span>
                </Link>
            ) : (
                <span className="flex items-center gap-1">
                    <Icon name="people" className="size-3.5" />
                    Written by {lesson.written_by ?? 'a person'}
                </span>
            )}
            <span>{[decided(lesson), ago(lesson.decided_at ?? lesson.created_at)].filter(Boolean).join(' · ')}</span>
        </span>
    );
}

/** What a person did with it, in a few words. */
function decided({ state, from, edited, decided_by }: Lesson): string | null {
    const by = decided_by ? ` by ${decided_by}` : '';
    if (state === 'dismissed') return `dismissed${by}`;
    if (state === 'retired') return `retired${by}`;
    if (state === 'kept' && from) return edited ? `reworded and kept${by}` : `kept${by}`;
    return null;
}

const dots = Object.fromEntries(groups.map((group) => [group.key, group]));

/** A dot for each run that was told it, in the color of how that run stands. */
function ToldRuns({ told }: { told: { run: number; status: RunStatus }[] }) {
    return (
        <span className="flex items-center gap-1.5">
            Told to
            <span className="flex items-center">
                {[...told].reverse().map(({ run, status }) => {
                    const group = dots[groupOf[status]];
                    return (
                        <Link
                            key={run}
                            href={`/runs/${run}`}
                            title={`Run #${run}: ${group.label.toLowerCase()}`}
                            className="flex size-5 items-center justify-center rounded hover:bg-tint"
                        >
                            <span className={`size-2.5 rounded-full ${group.dot}`} aria-hidden="true" />
                            <span className="sr-only">
                                Run #{run}: {group.label.toLowerCase()}
                            </span>
                        </Link>
                    );
                })}
            </span>
        </span>
    );
}

/** One press that keeps a lesson as it is, or puts it away. */
function Decide({
    action,
    away = false,
    icon,
    look,
    children,
}: {
    action: string;
    away?: boolean;
    icon: 'check' | 'close' | 'trash' | 'retry';
    look: string;
    children: string;
}) {
    return (
        <Form action={action} method={away ? 'delete' : 'post'} options={{ preserveScroll: true }}>
            {({ errors, processing }) => (
                <>
                    <button type="submit" disabled={processing} className={look}>
                        <Icon name={icon} />
                        {children}
                    </button>
                    {errors.text && <p className="mt-1 max-w-sm text-sm text-stop">{errors.text}</p>}
                </>
            )}
        </Form>
    );
}

/** What an agent is told, in a person's words. */
export function LessonForm({
    action,
    projects,
    projectId,
    text,
    path,
    button,
    onDone,
    onCancel,
}: {
    action: string;
    /** The projects to choose from, for one that isn't about a project yet. */
    projects?: { id: number; name: string }[];
    projectId?: number;
    text?: string;
    path?: string | null;
    button: string;
    onDone: () => void;
    onCancel: () => void;
}) {
    const [written, setWritten] = useState(text ?? '');
    const left = MOST_TEXT - written.trim().length;
    return (
        <Form
            action={action}
            method="post"
            options={{ preserveScroll: true }}
            onSuccess={() => {
                if (projects) draftSent();
                onDone();
            }}
        >
            {({ errors, processing }) => (
                <div className="space-y-3">
                    {projects && projects.length === 1 && (
                        <input type="hidden" name="project_id" value={projects[0].id} />
                    )}
                    {projects && projects.length > 1 && (
                        <label className="block text-sm font-medium">
                            Project
                            <select
                                name="project_id"
                                defaultValue={projectId ?? projects[0].id}
                                className="mt-1 block min-h-10 w-full max-w-xs rounded-lg border border-rule bg-white px-3 text-sm font-normal"
                            >
                                {projects.map((project) => (
                                    <option key={project.id} value={project.id}>
                                        {project.name}
                                    </option>
                                ))}
                            </select>
                        </label>
                    )}
                    <label className="block text-sm font-medium">
                        <span className="flex justify-between gap-3">
                            What every agent should know
                            <span
                                className={`text-xs font-normal tabular-nums ${left < 0 ? 'text-stop' : 'text-muted'}`}
                            >
                                {left}
                            </span>
                        </span>
                        <textarea
                            name="text"
                            rows={3}
                            value={written}
                            onChange={(event) => setWritten(event.target.value)}
                            placeholder="The tests need the sample data: run the seeder first."
                            aria-invalid={errors.text ? true : undefined}
                            className="mt-1 w-full rounded-lg border border-rule p-3 text-sm font-normal"
                        />
                    </label>
                    <label className="block text-sm font-medium">
                        About one file or folder <span className="font-normal text-muted">(optional)</span>
                        <input
                            name="path"
                            defaultValue={path ?? ''}
                            placeholder="tests"
                            className="mt-1 block min-h-10 w-full max-w-xs rounded-lg border border-rule px-3 font-mono text-sm font-normal"
                        />
                    </label>
                    {(errors.text ?? errors.path ?? errors.project_id) && (
                        <p role="alert" className="text-sm text-stop">
                            {errors.text ?? errors.path ?? errors.project_id}
                        </p>
                    )}
                    <div className="flex flex-wrap gap-2">
                        <button type="submit" disabled={processing || !written.trim() || left < 0} className={primary}>
                            <Icon name="check" />
                            {button}
                        </button>
                        <button type="button" onClick={onCancel} className={quiet}>
                            Cancel
                        </button>
                    </div>
                </div>
            )}
        </Form>
    );
}

/** The most characters a lesson may have, as the trust core counts them. */
export const MOST_TEXT = 300;
