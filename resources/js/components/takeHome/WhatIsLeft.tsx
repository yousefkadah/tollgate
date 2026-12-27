import { router, usePoll } from '@inertiajs/react';
import { type ReactNode, useEffect, useState } from 'react';

import CommandBox from '../CommandBox';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { Stepper } from '../progress';
import { Picture } from './Picture';
import {
    type Home,
    type HomeKey,
    aboutForm,
    aboutWhole,
    current,
    explain,
    headline,
    hostNames,
    labelOf,
    named,
    pushesTo,
    requestOn,
    toForm,
} from './way';

/** How often it looks again while there is a command to run beside the page. */
const LOOK_MS = 10_000;

const only = { only: ['home'] };

const card = 'mb-6 rounded-xl border border-sign/40 bg-white p-4 shadow-sm ring-4 ring-sign/5 sm:p-5';

/** While Git looks in the folder. */
export function Looking() {
    return (
        <section id="take-home" className={`${card} flex items-center gap-3 text-sm text-muted`}>
            <span className="size-5 shrink-0 animate-spin rounded-full border-2 border-sign/30 border-t-sign motion-reduce:animate-none" />
            Looking how far the change is in the folder
        </section>
    );
}

/**
 * What is left after the approval: the way of the change from the folder to the merge, with the one
 * thing to do next. It ticks itself off when its owner comes back to the page.
 */
export function WhatIsLeft({
    home,
    owner,
    mine,
    terminal,
}: {
    home: Home;
    owner: string;
    mine: boolean;
    /** Whether the change was handed over in this person's terminal, which goes on by itself. */
    terminal: boolean;
}) {
    const now = current(home);
    const [picked, setPicked] = useState<HomeKey | null>(null);
    const { back } = home;
    useLookAgain(now !== null || back !== null, home.next?.command != null || back !== null);
    // What was picked is a step to come, or one that is done: once the change moved on, so does the page.
    useEffect(() => setPicked(null), [now]);

    if (home.unread !== null) return <Unread home={home} />;
    const shown = picked === now ? null : picked;
    const about = shown ?? now;
    return (
        <section id="take-home" aria-labelledby="take-home-title" className={`${card} scroll-mt-20`}>
            <div className="mb-3 flex flex-wrap items-start justify-between gap-3">
                <h2 id="take-home-title" className="flex min-w-0 items-center gap-3 text-lg font-semibold">
                    <span
                        className={`flex size-9 shrink-0 items-center justify-center rounded-full ${now === null ? 'bg-sign text-white' : 'bg-amber text-ink'}`}
                    >
                        <Icon name={now === null ? 'check' : 'waiting'} className="size-5" />
                    </span>
                    <span className="min-w-0 break-words" role="status">
                        {headline(home, mine)}
                    </span>
                </h2>
                {now !== null && (
                    <button
                        type="button"
                        onClick={() => router.reload(only)}
                        className="flex shrink-0 items-center gap-1.5 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm font-medium hover:border-sign hover:text-sign"
                    >
                        <Icon name="retry" className="size-4" />
                        Look again
                    </button>
                )}
            </div>
            <Picture home={home} shown={shown} />
            <div className="mt-3">
                <Stepper
                    items={home.steps.map(({ key, state }) => {
                        const [label, detail] = labelOf(home, key);
                        return { label, detail, state };
                    })}
                    picked={shown === null ? undefined : home.steps.findIndex((step) => step.key === shown)}
                    onPick={(index) => setPicked(home.steps[index].key === shown ? null : home.steps[index].key)}
                />
            </div>
            {home.unlike.length > 0 && <Unlike files={home.unlike} />}
            {about !== null && (
                <div className="mt-5 rounded-lg bg-paper p-4 text-sm">
                    <p className="break-words">
                        {shown !== null && <span className="font-medium">{labelOf(home, shown)[0]}. </span>}
                        {explain(home, about)}
                    </p>
                    {shown !== null ? (
                        <button
                            type="button"
                            onClick={() => setPicked(null)}
                            className="mt-2 font-medium text-sign hover:underline"
                        >
                            {now === null ? 'Close' : 'Back to what is next'}
                        </button>
                    ) : home.next ? (
                        <Next home={home} next={home.next} step={about} terminal={terminal} />
                    ) : (
                        !mine &&
                        !(about === 'merged' && home.remote) && (
                            <p className="mt-2 text-muted">{owner} does this in the folder.</p>
                        )
                    )}
                </div>
            )}
            {now === null &&
                shown === null &&
                (back !== null ? (
                    <div className="mt-5 rounded-lg bg-paper p-4 text-sm">
                        <p className="mb-2 break-words">
                            <span className="font-medium">Your folder is still on {home.branch}.</span> This takes it
                            back to {home.target}, with what is new there, so your next work starts from the newest
                            code.
                        </p>
                        <CommandBox command={back} />
                    </div>
                ) : (
                    <p className="mt-4 text-sm text-muted">Nothing is left to do. Press a step to read what it did.</p>
                ))}
        </section>
    );
}

/** Looks again when the person comes back from their terminal, and now and then beside it. */
function useLookAgain(left: boolean, beside: boolean) {
    const { start, stop } = usePoll(LOOK_MS, only, { autoStart: false });
    useEffect(() => {
        if (beside) start();
        else stop();
        return stop;
    }, [beside, start, stop]);
    useEffect(() => {
        if (!left) return;
        const look = () => document.visibilityState === 'visible' && router.reload(only);
        window.addEventListener('focus', look);
        document.addEventListener('visibilitychange', look);
        return () => {
            window.removeEventListener('focus', look);
            document.removeEventListener('visibilitychange', look);
        };
    }, [left]);
}

function Next({
    home,
    next,
    step,
    terminal,
}: {
    home: Home;
    next: NonNullable<Home['next']>;
    step: HomeKey;
    terminal: boolean;
}) {
    if (step === 'merged' && home.remote !== null) {
        return (
            <>
                <OnTheHost home={home} next={next} />
                {next.merge && <Alone home={home} merge={next.merge} />}
            </>
        );
    }
    return (
        <>
            {home.whole && (
                <>
                    {step === 'folder' && terminal && (
                        <p className="mt-3 flex items-start gap-2 font-medium">
                            <Icon name="terminal" className="mt-0.5 size-4 shrink-0" />
                            Is the terminal still open where you handed the change over? Then it already asks you there.
                        </p>
                    )}
                    <p className="mt-4 mb-2 font-medium">Run this in a terminal</p>
                    <CommandBox command={home.whole} />
                    <p className="mt-2 text-muted">{aboutWhole(home)}</p>
                </>
            )}
            {next.command && (
                <Instead title="Only this step, as a plain Git command">
                    <CommandBox command={next.command} />
                    {step === 'committed' && (
                        <p className="mt-2 text-muted">
                            Change the words between the quotes if you like others. To read the change first, run{' '}
                            <code className="font-mono text-ink">git diff --staged</code> there.
                        </p>
                    )}
                </Instead>
            )}
            {next.merge && <Alone home={home} merge={next.merge} />}
        </>
    );
}

/** Another way to do the same, for those who want it. */
function Instead({ title, children }: { title: string; children: ReactNode }) {
    return (
        <details className="mt-4">
            <summary className="cursor-pointer font-medium text-sign">{title}</summary>
            <div className="mt-2">{children}</div>
        </details>
    );
}

function Alone({ home, merge }: { home: Home; merge: string }) {
    return (
        <Instead title="Working alone? Merge it in your folder instead">
            <p className="mb-2 text-muted">
                This takes it into {home.target} without a request
                {home.remote ? `. You push ${home.target} to ${pushesTo(home)} after that` : ''}.
            </p>
            <CommandBox command={merge} />
        </Instead>
    );
}

/** Tollgate can't see how far these three are, so it shows them all, in their order. */
function OnTheHost({ home, next }: { home: Home; next: NonNullable<Home['next']> }) {
    const branch = (name: string | null) => <code className="font-mono break-words text-ink">{name}</code>;
    return (
        <ol className="mt-4 space-y-5">
            <Part number={1} title={`Create the ${requestOn(home.host)}`}>
                {next.open ? (
                    <>
                        <a
                            href={next.open.url}
                            target="_blank"
                            rel="noreferrer"
                            className="inline-flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep"
                        >
                            <Logo service={next.open.host} name={hostNames[next.open.host]} size="size-6" />
                            {toForm(next.open.host)}
                        </a>
                        <p className="mt-2 text-muted">
                            {aboutForm(next.open.host)} Check that it goes into {branch(home.target)}.
                        </p>
                    </>
                ) : (
                    <p className="text-muted">
                        On {pushesTo(home)}, from {branch(home.branch)} into {branch(home.target)}.
                    </p>
                )}
            </Part>
            <Part number={2} title="Merge it there">
                <p className="text-muted">
                    Its checks may have to pass first, which can take a while. Go on once it says there that it is
                    merged.
                </p>
            </Part>
            {home.whole && (
                <Part number={3} title="Let your folder know">
                    <CommandBox command={home.whole} />
                    <p className="mt-2 text-muted">{aboutWhole(home)}</p>
                    {next.fetch && (
                        <Instead title="Only this step, as a plain Git command">
                            <CommandBox command={next.fetch} />
                        </Instead>
                    )}
                </Part>
            )}
        </ol>
    );
}

function Part({ number, title, children }: { number: number; title: string; children: ReactNode }) {
    return (
        <li className="flex gap-3">
            <span
                aria-hidden
                className="flex size-6 shrink-0 items-center justify-center rounded-full border border-rule bg-white text-xs font-semibold"
            >
                {number}
            </span>
            <div className="min-w-0 flex-1">
                <p className="mb-2 font-medium">{title}</p>
                {children}
            </div>
        </li>
    );
}

function Unlike({ files }: { files: string[] }) {
    return (
        <div className="mt-5 flex items-start gap-3 rounded-lg border border-amber/60 bg-amber/10 p-4 text-sm">
            <Icon name="warning" className="mt-0.5 size-5 shrink-0" />
            <div className="min-w-0">
                <p className="font-medium">
                    {files.length === 1 ? 'One file isn’t' : `${files.length} files aren’t`} as approved
                </p>
                <p className="mt-0.5 break-words">
                    <span className="font-mono text-xs">{named(files)}</span>
                </p>
                <p className="mt-1 text-muted">
                    A later edit, a formatter or a file left out does that. Nobody approved the difference here, so read
                    it before it goes on.
                </p>
            </div>
        </div>
    );
}

/** Tollgate can't look, so it says what to do once, as a command. */
function Unread({ home }: { home: Home }) {
    return (
        <section id="take-home" aria-labelledby="take-home-title" className={`${card} scroll-mt-20`}>
            <h2 id="take-home-title" className="flex items-center gap-3 text-lg font-semibold">
                <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-sign text-white">
                    <Icon name="check" className="size-5" />
                </span>
                Approved. Take the change into your folder
            </h2>
            <p className="mt-1 mb-4 text-sm text-muted">
                This puts exactly what was approved on a new branch, <code className="font-mono">{home.branch}</code>,
                staged for you to commit. If you did that already, nothing is left to do here.
            </p>
            {home.next?.command && <CommandBox command={home.next.command} />}
            <p className="mt-4 flex items-start gap-2 text-sm text-muted">
                <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                <span className="min-w-0 break-words">
                    Tollgate can’t look in the folder, so it can’t tell how far you are: {home.unread}
                </span>
            </p>
        </section>
    );
}
