import { Link } from '@inertiajs/react';

import type { AgentRun } from '../../types';
import { Said } from '../Said';
import { Icon } from '../icons';
import { type RunGroup, groupFor, groups } from '../progress';
import { type Marks, mark, useMarks } from './marks';
import { LONGEST_TASK, taskOf } from './task';
import type { Analysis, Fix, Passage, Point } from './types';

/** How a point's runs stand, from what still goes on to what came to nothing. */
const words: Record<RunGroup, string> = {
    in_progress: 'is at work on it',
    awaiting_approval: 'waits for a person',
    done: 'is done',
    stopped: 'was stopped',
};
const looks: Record<RunGroup, string> = {
    in_progress: 'bg-live text-ink',
    awaiting_approval: 'bg-amber text-ink',
    done: 'bg-sign text-white',
    stopped: 'bg-white text-ink ring-1 ring-stop/60',
};

type Found = Passage & { point: Point };
const isPoint = (passage: Passage): passage is Found => passage.point !== null;

/** The runs about a point, the latest last. One about the whole report is about each point. */
const runsOf = (fixes: Fix[], number: number) =>
    fixes.filter(({ points }) => points.length === 0 || points.includes(number));

/**
 * What a run that only analyzed found. Whoever may start runs ticks points in it, adds notes, and starts the run
 * that does something about them.
 */
export function Report({ run, analysis }: { run: AgentRun; analysis: Analysis }) {
    const { passages, fixes, may_start } = analysis;
    const marks = useMarks(run.id);
    const found = passages.filter(isPoint);
    const groupsOf = (number: number) =>
        runsOf(fixes, number).map((fix) => ({ fix, group: groupFor(fix, analysis.left_alone) }));
    // What a run already does something about isn't ticked by itself, or two would change the same lines.
    const open = found.filter(({ point }) => groupsOf(point.number).every(({ group }) => group === 'stopped'));
    const ticked = found.filter(({ point }) => marks.ticked.includes(point.number));
    const tick = (numbers: number[]) => mark(run.id, { ticked: numbers });
    const toggle = (number: number) =>
        tick(marks.ticked.includes(number) ? marks.ticked.filter((n) => n !== number) : [...marks.ticked, number]);

    return (
        <div className="rounded-xl border border-rule bg-white shadow-sm">
            {found.length > 0 && (
                <div className="border-b border-rule p-4 sm:px-6">
                    <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
                        <p className="font-semibold">
                            {found.length === 1 ? 'One point' : `${found.length} points`}
                            {may_start && (
                                <span className="font-normal text-muted">. Tick what the next run fixes.</span>
                            )}
                        </p>
                        {may_start && (
                            <p className="flex gap-4 text-sm">
                                {open.length > 0 && (
                                    <button
                                        type="button"
                                        onClick={() => tick(open.map(({ point }) => point.number))}
                                        className="text-sign hover:underline"
                                    >
                                        {open.length === found.length ? 'Tick all' : 'Tick all that have no run'}
                                    </button>
                                )}
                                {ticked.length > 0 && (
                                    <button
                                        type="button"
                                        onClick={() => tick([])}
                                        className="text-sign hover:underline"
                                    >
                                        Tick none
                                    </button>
                                )}
                            </p>
                        )}
                    </div>
                    <ol className="mt-3 flex flex-wrap gap-1.5">
                        {found.map(({ point }) => {
                            const last = groupsOf(point.number).at(-1);
                            const isTicked = marks.ticked.includes(point.number);
                            const stands = [last && `run ${last.fix.id} ${words[last.group]}`, isTicked && 'ticked'];
                            return (
                                <li key={point.number}>
                                    <a
                                        href={`#point-${point.number}`}
                                        title={point.title}
                                        aria-label={[point.title, ...stands.filter(Boolean)].join(', ')}
                                        className={`flex size-8 items-center justify-center rounded-lg text-sm font-medium tabular-nums ${
                                            last ? looks[last.group] : 'bg-paper text-muted'
                                        } ${isTicked ? 'outline-2 outline-offset-1 outline-sign' : ''}`}
                                    >
                                        {last?.group === 'done' ? <Icon name="check" /> : point.number}
                                    </a>
                                </li>
                            );
                        })}
                    </ol>
                </div>
            )}

            <div className="space-y-3 p-4 leading-relaxed sm:p-6">
                {passages.map((passage, index) =>
                    isPoint(passage) ? (
                        <OnePoint
                            key={index}
                            found={passage}
                            runs={groupsOf(passage.point.number)}
                            mayStart={may_start}
                            ticked={marks.ticked.includes(passage.point.number)}
                            note={marks.notes[passage.point.number] ?? ''}
                            onTick={() => toggle(passage.point.number)}
                            onNote={(note) => mark(run.id, { notes: { ...marks.notes, [passage.point.number]: note } })}
                        />
                    ) : (
                        <div key={index} className="max-w-3xl">
                            <Said text={passage.text} />
                        </div>
                    ),
                )}
            </div>

            {may_start && (
                <NextRun run={run} passages={passages} ticked={ticked} marks={marks} any={found.length > 0} />
            )}
        </div>
    );
}

function OnePoint({
    found: { text, point },
    runs,
    mayStart,
    ticked,
    note,
    onTick,
    onNote,
}: {
    found: Found;
    runs: { fix: Fix; group: RunGroup }[];
    mayStart: boolean;
    ticked: boolean;
    note: string;
    onTick: () => void;
    onNote: (note: string) => void;
}) {
    return (
        <div
            id={`point-${point.number}`}
            className={`-mx-2 flex max-w-3xl scroll-mt-20 gap-3 rounded-lg px-2 py-2 sm:-mx-3 sm:px-3 ${ticked ? 'bg-tint' : ''}`}
        >
            {mayStart && (
                <input
                    type="checkbox"
                    checked={ticked}
                    onChange={onTick}
                    aria-label={`Fix this: ${point.title}`}
                    className="mt-1 size-5 shrink-0 cursor-pointer accent-sign"
                />
            )}
            <div className="min-w-0 grow">
                <Said text={text} />
                {runs.length > 0 && (
                    <ul className="mt-2 flex flex-wrap gap-2 text-sm">
                        {runs.map(({ fix, group }) => (
                            <li key={fix.id}>
                                <Link
                                    href={`/runs/${fix.id}`}
                                    className="flex items-center gap-1.5 rounded-full border border-rule bg-white px-3 py-1 hover:border-sign"
                                >
                                    <span
                                        aria-hidden="true"
                                        className={`size-2 rounded-full ${groups.find(({ key }) => key === group)!.dot}`}
                                    />
                                    Run {fix.id} {words[group]}
                                </Link>
                            </li>
                        ))}
                    </ul>
                )}
                {ticked && (
                    <label className="mt-3 block text-sm">
                        <span className="text-muted">Your note for the agent on this point, if you have one</span>
                        <textarea
                            rows={2}
                            dir="auto"
                            value={note}
                            onChange={(event) => onNote(event.target.value)}
                            className="mt-1 field-sizing-content min-h-16 w-full rounded-lg border border-rule bg-white p-2.5"
                        />
                    </label>
                )}
            </div>
        </div>
    );
}

/** What the next run gets, and the button that opens its form with the task written. It stays in view. */
function NextRun({
    run,
    passages,
    ticked,
    marks,
    any,
}: {
    run: AgentRun;
    passages: Passage[];
    ticked: Found[];
    marks: Marks;
    /** Whether the report has points to tick. */
    any: boolean;
}) {
    const ready = !any || ticked.length > 0;
    const points = ticked.map(({ point, text }) => ({ ...point, text }));
    const whole = passages.map((passage) => passage.text).join('\n\n');
    const task = taskOf({ run: run.id, commit: run.base_commit, points, text: whole, hidden: [] }, marks);
    const tooLong = ready && task.length > LONGEST_TASK;
    const numbers = points.map((point) => point.number).join(',');
    const href = `/runs/create?project_id=${run.project_id}&report=${run.id}${any ? `&points=${numbers}` : ''}`;
    return (
        <div className="sticky bottom-0 rounded-b-xl border-t border-rule bg-white p-4 shadow-[0_-8px_16px_-12px_rgb(9_21_64/0.35)] sm:px-6">
            {ready && (
                <label className="mb-3 block text-sm">
                    <span className="font-medium">Anything else the agent should know?</span>
                    <textarea
                        rows={1}
                        dir="auto"
                        value={marks.more}
                        onChange={(event) => mark(run.id, { more: event.target.value })}
                        className="mt-1 field-sizing-content max-h-32 min-h-10 w-full rounded-lg border border-rule px-2.5 py-2"
                    />
                </label>
            )}
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                {ready && !tooLong ? (
                    <Link
                        href={href}
                        className="flex items-center gap-2 rounded-lg bg-sign px-4 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep"
                    >
                        <Icon name="runs" />
                        {any
                            ? `Fix ${ticked.length === 1 ? 'this point' : `these ${ticked.length} points`}`
                            : 'Start a run from this report'}
                    </Link>
                ) : (
                    <p className="flex items-center gap-2 text-sm">
                        <Icon name={tooLong ? 'warning' : 'check'} className="size-4 shrink-0 text-sign" />
                        {!tooLong
                            ? 'Tick a point, and a button to fix it comes here.'
                            : any
                              ? 'That is more than one run can be told. Tick fewer, and start another run for the rest.'
                              : 'This report is longer than what a run can be told. Start a run yourself, and paste the part that matters.'}
                    </p>
                )}
                {ready && !tooLong && (
                    <p className="text-sm text-muted">Nothing starts yet. You read the task first.</p>
                )}
            </div>
        </div>
    );
}

/** Where a run came from, on its own page. */
export function FromReport({ run, titles }: { run: number; titles: string[] }) {
    return (
        <div className="mt-2 max-w-3xl text-sm">
            <p className="flex items-center gap-1.5 text-muted">
                <Icon name="analyze" className="size-4 shrink-0" />
                <span>
                    From the report of{' '}
                    <Link href={`/runs/${run}#report`} className="text-sign hover:underline">
                        run {run}
                    </Link>
                </span>
            </p>
            {titles.length > 1 && (
                <ul className="mt-1 ml-5.5 list-disc pl-4 text-muted">
                    {titles.map((title, index) => (
                        <li key={index} dir="auto">
                            {title}
                        </li>
                    ))}
                </ul>
            )}
        </div>
    );
}
