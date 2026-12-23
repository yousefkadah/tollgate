import { Link } from '@inertiajs/react';
import { useState } from 'react';

import Layout from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { useDraft } from '../../components/helper/store';
import { Icon } from '../../components/icons';
import { LessonCard, LessonForm } from '../../components/lessons/Card';
import { Loop } from '../../components/lessons/Loop';
import { lessonsOf } from '../../components/lessons/OnRun';
import { together } from '../../components/lessons/way';
import type { FirstTime, Lesson, OnTheWay, Standing } from '../../components/lessons/types';
import { ProjectMark, ProjectName } from '../../components/projects/Mark';
import { useChoice } from '../../components/projects/choice';

interface Props {
    /** Those to decide about first, then the kept ones, then the latest put away. */
    lessons: Lesson[];
    standings: Standing[];
    onTheWay: OnTheWay[];
    /** How many a project may keep. */
    most: number;
}

export default function Index({ lessons, standings, onTheWay, most }: Props) {
    const { project: narrowed } = useChoice();
    const draft = useDraft('lesson');
    const [writing, setWriting] = useState(draft !== null);
    const open = lessons.filter((lesson) => lesson.state === 'proposed');
    const kept = lessons.filter((lesson) => lesson.state === 'kept');
    const away = lessons.filter((lesson) => lesson.state === 'dismissed' || lesson.state === 'retired');
    const writable = standings.filter((standing) => standing.may_write);
    const off = standings.filter((standing) => standing.on === false);
    const told = new Set(lessons.flatMap((lesson) => lesson.told.map(({ run }) => run))).size;
    const several = standings.length > 1;

    return (
        <Layout title="Lessons">
            <div className="mb-6 flex flex-wrap items-start justify-between gap-4">
                <div className="max-w-3xl">
                    <h1 className="text-2xl font-semibold">Lessons</h1>
                    <p className="mt-2 text-sm text-muted">
                        What one agent finds out the hard way, the next one {narrowed && `on ${narrowed.name} `}starts
                        with. Nothing is passed on until you keep it.
                    </p>
                </div>
                {writable.length > 0 && !writing && (
                    <button
                        type="button"
                        onClick={() => setWriting(true)}
                        className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                    >
                        <Icon name="plus" />
                        Write one
                    </button>
                )}
            </div>

            {writing && writable.length > 0 && (
                <section
                    aria-label="Write a lesson"
                    className="mb-6 rounded-2xl border border-rule bg-white p-5 shadow-sm"
                >
                    {draft && <DraftNote next="Read it as if you wrote it: every later agent is told these words." />}
                    <LessonForm
                        key={draft?.fields.text}
                        action="/lessons"
                        projects={writable}
                        projectId={draft?.fields.project_id ?? narrowed?.id}
                        text={draft?.fields.text}
                        path={draft?.fields.path}
                        button="Keep it"
                        onDone={() => setWriting(false)}
                        onCancel={() => setWriting(false)}
                    />
                </section>
            )}

            <Loop
                counts={{
                    approve: {
                        value: onTheWay.length,
                        says: onTheWay.length === 1 ? 'change waits' : 'changes wait',
                        waits: true,
                    },
                    keep: { value: open.length, says: 'to decide', waits: true },
                    next: { value: kept.length, says: 'kept' },
                }}
            />

            {off.length > 0 && (
                <p className="mb-6 flex flex-wrap items-center gap-x-2 gap-y-1 rounded-xl border border-rule bg-white px-4 py-3 text-sm">
                    <Icon name="rules" className="size-4 text-sign" />
                    The rules turn lessons off for {off.map((standing) => standing.name).join(', ')}: its agents leave
                    none and are told none.
                    <Link href="/rule-sets" className="text-sign hover:underline">
                        See the rules
                    </Link>
                </p>
            )}

            {open.length > 0 && (
                <Part
                    title="Decide"
                    count={open.length}
                    waits
                    note="Keep what is true, useful and not in the code yet."
                >
                    <ul className="grid gap-3 lg:grid-cols-2">
                        {open.map((lesson) => (
                            <LessonCard key={lesson.id} lesson={lesson} project={several} />
                        ))}
                    </ul>
                </Part>
            )}

            {onTheWay.length > 0 && (
                <Part title="On the way" note="They come here once you approve the change they were learned on.">
                    <ul className="divide-y divide-rule overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
                        {onTheWay.map((run) => (
                            <li key={run.run}>
                                <Link
                                    href={`/runs/${run.run}`}
                                    className="flex min-h-12 items-center gap-3 px-4 py-2 text-sm hover:bg-paper/60"
                                >
                                    <ProjectMark id={run.project_id} />
                                    <span className="min-w-0 flex-1 truncate font-medium">{run.title}</span>
                                    <span className="shrink-0 rounded-full bg-amber/25 px-2.5 py-0.5 text-xs font-medium">
                                        {lessonsOf(run.lessons)}
                                    </span>
                                    <Icon name="arrow" className="size-4 shrink-0 text-muted" />
                                </Link>
                            </li>
                        ))}
                    </ul>
                </Part>
            )}

            <Part
                title="What agents are told"
                note={
                    told > 0
                        ? `${told === 1 ? '1 run was' : `${told} of the latest runs were`} told some of these.`
                        : undefined
                }
            >
                {kept.length === 0 ? (
                    <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-sm text-muted">
                        {open.length > 0
                            ? 'Nothing yet. Keep a lesson above and the next agent is told it.'
                            : 'Nothing yet. When an agent learns something on a change you approve, it shows up here for you to keep.'}
                    </p>
                ) : (
                    <div className="space-y-6">
                        {standings
                            .filter((standing) => kept.some((lesson) => lesson.project_id === standing.id))
                            .map((standing) => (
                                <Kept
                                    key={standing.id}
                                    standing={standing}
                                    lessons={kept.filter((lesson) => lesson.project_id === standing.id)}
                                    most={most}
                                />
                            ))}
                    </div>
                )}
            </Part>

            <RightFirstTime {...together(standings)} />

            {away.length > 0 && (
                <details className="mb-8">
                    <summary className="min-h-9 cursor-pointer text-sm font-medium text-muted hover:text-sign">
                        Dismissed or retired ({away.length})
                    </summary>
                    <ul className="mt-3 grid gap-3 lg:grid-cols-2">
                        {away.map((lesson) => (
                            <LessonCard key={lesson.id} lesson={lesson} project={several} />
                        ))}
                    </ul>
                </details>
            )}
        </Layout>
    );
}

function Part({
    title,
    count,
    waits = false,
    note,
    children,
}: {
    title: string;
    count?: number;
    waits?: boolean;
    note?: string;
    children: React.ReactNode;
}) {
    return (
        <section aria-label={title} className="mb-8">
            <div className="mb-3 flex flex-wrap items-baseline gap-x-3 gap-y-1">
                <h2 className="flex items-center gap-2 text-lg font-semibold">
                    {title}
                    {count !== undefined && (
                        <span
                            className={`rounded-full px-2.5 py-0.5 text-xs font-semibold tabular-nums ${waits ? 'bg-amber' : 'bg-tint text-sign'}`}
                        >
                            {count}
                        </span>
                    )}
                </h2>
                {note && <p className="text-sm text-muted">{note}</p>}
            </div>
            {children}
        </section>
    );
}

/** A project's kept lessons beside what the next agent there reads. */
function Kept({ standing, lessons, most }: { standing: Standing; lessons: Lesson[]; most: number }) {
    return (
        <div>
            <p className="mb-2.5 flex items-center gap-3 text-sm">
                <ProjectName id={standing.id} name={standing.name} />
                <span
                    role="img"
                    aria-label={`${lessons.length} of at most ${most}`}
                    className="flex h-1.5 w-24 overflow-hidden rounded-full bg-rule"
                >
                    <span className="rounded-full bg-sign" style={{ width: `${(lessons.length / most) * 100}%` }} />
                </span>
                <span className="text-xs text-muted tabular-nums">
                    {lessons.length} of {most}
                </span>
            </p>
            <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)]">
                <ul className="space-y-3">
                    {lessons.map((lesson) => (
                        <LessonCard key={lesson.id} lesson={lesson} />
                    ))}
                </ul>
                {standing.on !== false && standing.brief && <Preview brief={standing.brief} />}
            </div>
        </div>
    );
}

/** The next agent's task with the lessons under it, word for word. */
function Preview({ brief }: { brief: string }) {
    return (
        <figure className="overflow-hidden rounded-xl bg-ink text-sm text-white shadow-sm lg:sticky lg:top-6">
            <figcaption className="flex items-center gap-2 border-b border-white/15 px-4 py-2.5 text-xs text-white/75">
                <Icon name="terminal" className="size-4" />
                What the next agent reads
            </figcaption>
            <div className="max-h-96 overflow-y-auto p-4 font-mono text-xs leading-relaxed break-words whitespace-pre-wrap">
                <p className="mb-3 rounded border border-dashed border-white/35 px-3 py-2 text-white/75">
                    Its task, as you wrote it
                </p>
                {/* Agents get the line as three dashes. */}
                <hr className="mb-3 border-white/25" />
                {brief.replace(/^-+\s*/, '')}
            </div>
        </figure>
    );
}

/** How often a first attempt passed its checks, told lessons or not. */
function RightFirstTime({ with: told, without }: { with: FirstTime; without: FirstTime }) {
    if (told.of === 0) return null;
    return (
        <Part title="Right the first time">
            <div className="rounded-xl border border-rule bg-white p-5 shadow-sm">
                <Share label="Told lessons" {...told} color="bg-sign" />
                <Share label="Told none" {...without} color="bg-live" />
                <p className="mt-3 text-xs text-muted">
                    First attempts whose checks passed. It is a count, not a proof: the tasks weren’t the same.
                </p>
            </div>
        </Part>
    );
}

function Share({ label, passed, of, color }: FirstTime & { label: string; color: string }) {
    return (
        <p className="flex flex-wrap items-center gap-x-3 gap-y-1 py-1.5 text-sm sm:flex-nowrap">
            <span className="w-28 shrink-0">{label}</span>
            <span
                aria-hidden="true"
                className="order-last h-3 w-full overflow-hidden rounded bg-paper sm:order-none sm:flex-1"
            >
                <span className={`block h-full rounded ${color}`} style={{ width: `${of && (passed / of) * 100}%` }} />
            </span>
            <span className="ml-auto w-20 shrink-0 text-right text-muted tabular-nums">
                {of === 0 ? 'none yet' : `${passed} of ${of}`}
            </span>
        </p>
    );
}
