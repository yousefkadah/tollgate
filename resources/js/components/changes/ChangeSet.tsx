import { Link, router } from '@inertiajs/react';

import type { Project, RunStatus } from '../../types';
import { Icon, type IconName } from '../icons';
import { Logo } from '../logos';
import { hostNames } from '../map/LoopScene';
import { Text } from './Text';

export interface ChangeInSet {
    /** Its latest attempt. `null` in a project this person doesn't see. */
    id: number | null;
    /** When it merges, one after the change it follows. */
    step: number;
    follows: number | null;
    project: string;
    code_host: Project['code_host'];
    title: string | null;
    status: RunStatus;
    standing: 'merged' | 'open' | 'stopped';
    url: string | null;
    here: boolean;
}

type Look = { says: string; icon: IconName; look: string };

function lookOf(change: ChangeInSet): Look {
    if (change.standing === 'merged')
        return {
            says: change.url ? 'Merged' : 'Delivered',
            icon: 'check',
            look: 'bg-sign text-white',
        };
    if (change.standing === 'stopped') return { says: 'Stopped', icon: 'stop', look: 'bg-stop text-white' };
    if (change.status === 'awaiting_approval')
        return { says: 'Waiting for approval', icon: 'waiting', look: 'bg-amber text-ink' };
    if (change.status === 'awaiting_plan')
        return { says: 'Its plan waits', icon: 'waiting', look: 'bg-amber text-ink' };
    if (change.url) return { says: 'Pull request open', icon: 'merged', look: 'bg-live/20 text-ink' };
    return { says: 'Under way', icon: 'progress', look: 'bg-live/20 text-ink' };
}

/** The changes to several projects that belong together, in the order they merge. */
export default function ChangeSet({
    changes,
    run,
    mayLetGo,
}: {
    changes: ChangeInSet[];
    run: number;
    mayLetGo: boolean;
}) {
    if (changes.length === 0) return null;
    const steps = [...new Set(changes.map((change) => change.step))];
    const merged = changes.filter((change) => change.standing === 'merged').length;
    const here = changes.find((change) => change.here);
    const followed = changes.find((change) => change.id !== null && change.id === here?.follows);
    return (
        <section
            aria-labelledby="set-title"
            className="mb-6 rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 id="set-title" className="flex items-center gap-2 text-sm font-medium">
                    <Icon name="chain" className="size-4" />
                    Changes that belong together
                </h2>
                <span className="text-xs text-muted">
                    {merged} of {changes.length} merged
                </span>
            </div>
            <ol className="mt-4">
                {steps.map((step, index) => {
                    const at = changes.filter((change) => change.step === step);
                    const done = at.every((change) => change.standing === 'merged');
                    return (
                        <li key={step} className="relative flex gap-3 pb-4 last:pb-0">
                            {index < steps.length - 1 && (
                                <span
                                    aria-hidden="true"
                                    className={`absolute top-7 bottom-0 left-3.5 w-0.5 -translate-x-1/2 ${done ? 'bg-sign' : 'bg-rule'}`}
                                />
                            )}
                            <span
                                className={`relative flex size-7 shrink-0 items-center justify-center rounded-full text-xs font-semibold ${done ? 'bg-sign text-white' : 'border border-rule bg-paper text-muted'}`}
                            >
                                {done ? <Icon name="check" className="size-4" /> : step}
                            </span>
                            <ul className="grid min-w-0 flex-1 gap-2 md:grid-cols-2">
                                {at.map((change, place) => (
                                    <Change key={change.id ?? `hidden-${place}`} change={change} />
                                ))}
                            </ul>
                        </li>
                    );
                })}
            </ol>
            {followed && followed.standing !== 'merged' && (
                <div className="mt-4 flex flex-wrap items-center gap-3 rounded-lg bg-paper p-3 text-sm">
                    <p className="min-w-0 flex-1 basis-60">
                        {followed.standing === 'stopped'
                            ? `The change to ${followed.project} stopped before it merged, so Tollgate’s check on this one fails.`
                            : `Tollgate’s check on this change passes only once the one to ${followed.project} is merged.`}
                    </p>
                    {mayLetGo && (
                        <button
                            type="button"
                            onClick={() => router.delete(`/runs/${run}/follows`, { preserveScroll: true })}
                            className="min-h-10 rounded-lg border border-rule bg-white px-3 font-medium hover:bg-tint"
                        >
                            Don’t wait for it
                        </button>
                    )}
                </div>
            )}
        </section>
    );
}

function Change({ change }: { change: ChangeInSet }) {
    const { says, icon, look } = lookOf(change);
    return (
        <li
            className={`flex min-w-0 flex-col gap-2 rounded-lg border p-3 text-sm ${change.here ? 'border-sign ring-2 ring-sign/20' : 'border-rule'}`}
        >
            <div className="flex flex-wrap items-center gap-2">
                {change.code_host === 'local' ? (
                    <Icon name="folder" className="size-4 shrink-0 text-muted" />
                ) : (
                    <Logo service={change.code_host} name={hostNames[change.code_host]} bare size="size-4" />
                )}
                <span className="min-w-0 flex-1 font-medium break-words">{change.project}</span>
                <span className={`flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium ${look}`}>
                    <Icon name={icon} className="size-3.5" />
                    {says}
                </span>
            </div>
            <p className="line-clamp-2 break-words text-muted">
                {change.title === null ? 'Ask a chief engineer if you need to see it.' : <Text text={change.title} />}
            </p>
            <p className="mt-auto flex flex-wrap gap-x-4 gap-y-1 text-xs">
                {change.here ? (
                    <span className="text-muted">This change</span>
                ) : (
                    change.id !== null && (
                        <Link href={`/runs/${change.id}`} className="text-sign hover:underline">
                            Run #{change.id}
                        </Link>
                    )
                )}
                {change.url && (
                    <a href={change.url} target="_blank" rel="noreferrer" className="text-sign hover:underline">
                        Its pull request
                    </a>
                )}
            </p>
        </li>
    );
}
