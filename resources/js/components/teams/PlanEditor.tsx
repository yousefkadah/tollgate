import { useState } from 'react';

import type { PlannedPart, TeamPlan } from '../../types';
import { Icon } from '../icons';
import { PathList } from '../rules/fields';
import { coders, stepsOf, without } from './scenes';

/** Changes who does what. The trust core reads the plan again before any agent starts. */
export function PlanEditor({
    plan,
    onChange,
    most,
    selected,
}: {
    plan: TeamPlan;
    onChange: (plan: TeamPlan) => void;
    /** The most agents the rules let share a task. */
    most: number;
    /** The part whose card is open to begin with. */
    selected: number | null;
}) {
    const [open, setOpen] = useState<number>(selected ?? 0);
    const { parts } = plan;
    const change = (index: number, part: Partial<PlannedPart>) =>
        onChange({ ...plan, parts: parts.map((one, place) => (place === index ? { ...one, ...part } : one)) });
    const add = () => {
        onChange({ ...plan, parts: [...parts, { title: '', task: '', paths: [], step: parts.at(-1)?.step ?? first }] });
        setOpen(parts.length);
    };
    const steps = stepsOf(parts).length;
    const coding = coders(parts).length;
    // A test writer has the first step to itself.
    const first = coding < parts.length ? 2 : 1;
    return (
        <div>
            <ul className="grid grid-cols-1 gap-2">
                {parts.map((part, index) =>
                    part.tests ? (
                        <li
                            key={index}
                            className="flex items-center gap-2.5 rounded-xl border border-dashed border-sign/40 bg-tint/40 px-4 py-3"
                        >
                            <span className="flex size-6 shrink-0 items-center justify-center rounded-full bg-sign text-white">
                                <Icon name="lock" className="size-3.5" />
                            </span>
                            <p className="min-w-0 text-sm">
                                <span className="font-medium">The tests come first.</span>{' '}
                                <span className="text-muted">
                                    An agent of their own writes them, and no part below may change one.
                                </span>
                            </p>
                        </li>
                    ) : (
                        <li key={index} className="rounded-xl border border-rule bg-white">
                            <div className="flex items-center gap-2 p-2">
                                <button
                                    type="button"
                                    aria-expanded={open === index}
                                    onClick={() => setOpen(open === index ? -1 : index)}
                                    className="flex min-h-10 min-w-0 flex-1 items-center gap-2.5 rounded-lg px-2 text-left hover:bg-paper"
                                >
                                    <span className="flex size-6 shrink-0 items-center justify-center rounded-full bg-tint text-xs font-semibold text-sign tabular-nums">
                                        {index + 1}
                                    </span>
                                    <span className="min-w-0 flex-1">
                                        <span className="block truncate text-sm font-medium">
                                            {part.title || 'A new part'}
                                        </span>
                                        <span className="block truncate font-mono text-xs text-muted">
                                            {part.paths.join(', ') || 'no files yet'}
                                        </span>
                                    </span>
                                    <Icon
                                        name="arrow"
                                        className={`size-4 shrink-0 text-muted transition-transform ${open === index ? '-rotate-90' : 'rotate-90'}`}
                                    />
                                </button>
                                {coding > 1 && (
                                    <button
                                        type="button"
                                        aria-label={`Remove part ${index + 1}`}
                                        title="Remove this part"
                                        onClick={() => {
                                            onChange({ ...plan, parts: without(parts, index) });
                                            setOpen(-1);
                                        }}
                                        className="flex size-10 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-stop/10 hover:text-stop"
                                    >
                                        <Icon name="trash" className="size-4" />
                                    </button>
                                )}
                            </div>
                            {open === index && (
                                <div className="grid grid-cols-1 gap-4 border-t border-rule p-4 md:grid-cols-2">
                                    <div className="grid grid-cols-1 content-start gap-4">
                                        <label className="block text-sm">
                                            <span className="mb-1 block font-medium">In a few words</span>
                                            <input
                                                value={part.title}
                                                maxLength={100}
                                                onChange={(event) => change(index, { title: event.target.value })}
                                                className="w-full rounded-lg border border-rule px-3 py-2"
                                            />
                                        </label>
                                        <div className="text-sm">
                                            <p className="mb-1 font-medium">What it may change</p>
                                            <PathList
                                                label={`What part ${index + 1} may change`}
                                                value={part.paths}
                                                onChange={(paths) => change(index, { paths })}
                                                placeholder="src/api/** or README.md"
                                                validate={() => null}
                                            />
                                            <p className="mt-1 text-xs text-muted">
                                                Everything else is locked for this agent.
                                            </p>
                                        </div>
                                        <div className="text-sm">
                                            <p className="mb-1 font-medium">When it works</p>
                                            <div
                                                className="flex flex-wrap gap-1.5"
                                                role="group"
                                                aria-label="When it works"
                                            >
                                                {Array.from(
                                                    { length: Math.min(steps + 2 - first, coding) },
                                                    (_, step) => step + first - 1,
                                                ).map((step) => (
                                                    <button
                                                        key={step}
                                                        type="button"
                                                        aria-pressed={part.step === step + 1}
                                                        onClick={() => change(index, { step: step + 1 })}
                                                        className={`min-h-9 rounded-lg border px-3 text-sm ${
                                                            part.step === step + 1
                                                                ? 'border-sign bg-tint font-medium text-sign'
                                                                : 'border-rule hover:border-sign'
                                                        }`}
                                                    >
                                                        Step {step + 1}
                                                    </button>
                                                ))}
                                            </div>
                                            <p className="mt-1 text-xs text-muted">
                                                Agents in the same step work at the same time. A later step sees what
                                                the earlier ones made.
                                            </p>
                                        </div>
                                    </div>
                                    <label className="flex min-w-0 flex-col text-sm">
                                        <span className="mb-1 block font-medium">What the agent is asked to do</span>
                                        <textarea
                                            value={part.task}
                                            rows={8}
                                            maxLength={4000}
                                            onChange={(event) => change(index, { task: event.target.value })}
                                            className="w-full flex-1 rounded-lg border border-rule p-3"
                                        />
                                    </label>
                                </div>
                            )}
                        </li>
                    ),
                )}
            </ul>
            {coding < most ? (
                <button
                    type="button"
                    onClick={add}
                    className="mt-2 flex min-h-10 items-center gap-1.5 rounded-lg border border-dashed border-rule px-3 text-sm text-sign hover:border-sign"
                >
                    <Icon name="plus" className="size-4" />
                    Add an agent
                </button>
            ) : (
                <p className="mt-2 text-xs text-muted">
                    Your rules let {most} agents share {first > 1 ? 'the code' : 'a task'}, so there is no room for
                    another.
                </p>
            )}
        </div>
    );
}
