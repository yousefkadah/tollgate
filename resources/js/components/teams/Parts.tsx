import { Link } from '@inertiajs/react';

import type { PartState, TeamPart } from '../../types';
import { Said } from '../Said';
import { Icon, type IconName } from '../icons';
import { lasting } from '../map/LoopScene';
import { Face } from './Face';
import { stepsOf } from './plan';

const signs: Partial<Record<PartState, [IconName, string]>> = {
    done: ['check', 'text-sign'],
    kept: ['lock', 'text-sign'],
    failed: ['stop', 'text-stop'],
    stopped: ['blocked', 'text-muted'],
};

/** Who does which part of the plan, one step under the other. Each part opens to what it was asked. */
export function Parts({
    parts,
    agent,
    own,
    open,
}: {
    parts: TeamPart[];
    agent: string;
    /** Whether the agents run on a person's own computer. */
    own: boolean;
    /** Whether everything is there to read at once, such as while the plan waits for its start. */
    open: boolean;
}) {
    const steps = stepsOf(parts);
    return (
        <ol className="grid grid-cols-1 gap-3">
            {steps.map((places, step) => (
                <li key={step} className="min-w-0">
                    {(steps.length > 1 || places.length > 1) && (
                        <p className="mb-1.5 text-xs text-muted">
                            {steps.length > 1 && `Step ${step + 1}`}
                            {places.length > 1 && (steps.length > 1 ? ', at the same time' : 'At the same time')}
                        </p>
                    )}
                    <ul className="divide-y divide-rule rounded-xl border border-rule">
                        {places.map((place) => (
                            <li key={place}>
                                <Part part={parts[place]} step={step} agent={agent} own={own} open={open} />
                            </li>
                        ))}
                    </ul>
                </li>
            ))}
        </ol>
    );
}

function Part({
    part,
    step,
    agent,
    own,
    open,
}: {
    part: TeamPart;
    step: number;
    agent: string;
    own: boolean;
    open: boolean;
}) {
    const sign = signs[part.state];
    const rest = part.paths.length - 1;
    return (
        <details open={open} className="group">
            <summary className="flex min-h-12 cursor-pointer list-none items-center gap-3 px-3 py-2 hover:bg-paper/60 [&::-webkit-details-marker]:hidden">
                <Face agent={agent} className="size-5 shrink-0" />
                <span className="min-w-0 flex-1 @2xl:flex @2xl:items-baseline @2xl:gap-3">
                    <span className="block text-sm font-medium break-words">{part.title}</span>
                    <span className="block truncate font-mono text-xs text-muted">
                        {part.paths[0]}
                        {rest > 0 && ` +${rest}`}
                    </span>
                </span>
                <span
                    className={`flex shrink-0 items-center gap-1 text-xs ${
                        part.state === 'failed'
                            ? 'font-medium text-stop'
                            : part.state === 'working'
                              ? 'font-medium text-live-deep'
                              : 'text-muted'
                    }`}
                >
                    {sign && <Icon name={sign[0]} className={`size-3.5 ${sign[1]}`} />}
                    {part.state === 'working' && (
                        <span className="size-2 shrink-0 rounded-full bg-live motion-safe:animate-pulse" />
                    )}
                    {says(part, step, own)}
                </span>
                <Icon
                    name="arrow"
                    className="size-4 shrink-0 rotate-90 text-muted transition-transform group-open:-rotate-90"
                />
            </summary>
            <div className="border-t border-rule bg-paper/40 px-3 py-3 text-sm">
                {part.failure && <p className="mb-3 rounded-lg bg-stop/10 px-3 py-2 text-stop">{part.failure}</p>}
                <div className="grid gap-4 @3xl:grid-cols-2">
                    <div className="min-w-0">
                        <p className="text-xs text-muted">What it is asked to do</p>
                        <p className="mt-1 max-h-60 overflow-y-auto break-words whitespace-pre-wrap">{part.task}</p>
                        <p className="mt-3 text-xs text-muted">
                            {part.tests ? 'The only places it may write to' : 'The only files it may change'}
                        </p>
                        <ul className="mt-1 flex flex-wrap gap-1.5">
                            {part.paths.map((path) => (
                                <li
                                    key={path}
                                    className="max-w-full rounded-md bg-white px-2 py-0.5 font-mono text-xs break-all ring-1 ring-rule"
                                >
                                    {path}
                                </li>
                            ))}
                        </ul>
                    </div>
                    {part.said && (
                        <div className="min-w-0">
                            <p className="text-xs text-muted">What it said when it was done</p>
                            <div className="mt-1 max-h-72 overflow-y-auto rounded-lg border border-rule bg-white p-3">
                                <Said text={part.said} />
                            </div>
                        </div>
                    )}
                </div>
                {part.run && (
                    <Link
                        href={`/runs/${part.run}`}
                        className="mt-3 inline-flex min-h-9 items-center gap-1 font-medium text-sign hover:underline"
                    >
                        Everything this agent did
                        <Icon name="arrow" className="size-4" />
                    </Link>
                )}
            </div>
        </details>
    );
}

/** Where one agent is, in a few words. */
function says(part: TeamPart, step: number, own: boolean): string {
    switch (part.state) {
        case 'later':
            return part.tests ? 'Goes first' : step === 0 ? 'Starts with the plan' : `Waits for step ${step}`;
        case 'waiting':
            return own ? 'Not open yet' : 'Waits for a worker';
        case 'working':
            return part.since ? `Working for ${lasting(part.since)}` : 'Working';
        case 'done':
            return part.files === null
                ? 'Done'
                : part.files === 0
                  ? 'Done, changed nothing'
                  : `Done, ${part.files} ${part.files === 1 ? 'file' : 'files'}`;
        case 'kept':
            return 'As they were last time';
        case 'failed':
            return 'Didn’t work out';
        case 'stopped':
            return 'Stopped';
    }
}
