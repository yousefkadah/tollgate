import type { ReactNode } from 'react';

import { Icon, type IconName } from '../icons';
import { lasting } from '../road/runs';
import { type CheckSoFar, type Checking, headline, isFresh, isLow, left, onBattery, shares, time } from './words';

const looks: Record<CheckSoFar['state'], { icon: IconName | null; circle: string; fill: string }> = {
    passed: { icon: 'check', circle: 'bg-sign text-white', fill: 'bg-sign' },
    failed: { icon: 'close', circle: 'bg-stop text-white', fill: 'bg-stop' },
    running: { icon: 'progress', circle: 'border-2 border-live bg-white text-live-deep', fill: 'bg-live' },
    waiting: { icon: null, circle: 'border-2 border-rule bg-white', fill: 'bg-live' },
};

/** Which check runs, about how long is left, and what may and may not be closed meanwhile. */
export function ChecksUnderWay({
    checking,
    terminal,
    lidOpen,
    battery,
}: {
    checking: Checking;
    /** Whether the change was handed over in this person's terminal, which isn't needed any more. */
    terminal: boolean;
    lidOpen: boolean;
    battery: number | null;
}) {
    const parts = shares(checking);
    const still = checking.silent_seconds !== null;
    return (
        <section
            aria-label="Checks under way"
            className={`mb-6 overflow-hidden rounded-xl border bg-white shadow-sm ${still ? 'border-amber' : 'border-rule'}`}
        >
            <header className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 px-4 pt-4 sm:px-5">
                <h2 className="font-semibold">{headline(checking)}</h2>
                <p className="text-lg font-semibold tabular-nums">{left(checking)}</p>
            </header>
            <div className="flex gap-1 px-4 pt-3 sm:px-5" aria-hidden="true">
                {parts.map(({ of, done }, index) => {
                    const { name, state } = checking.checks[index];
                    return (
                        <span
                            key={name}
                            className="h-2.5 min-w-2 overflow-hidden rounded-full bg-rule/70"
                            style={{ flexGrow: of * 100, flexBasis: 0 }}
                        >
                            <span
                                className={`block h-full rounded-full transition-[width] duration-1000 ease-linear motion-reduce:transition-none ${looks[state].fill}`}
                                style={{ width: `${done * 100}%` }}
                            />
                        </span>
                    );
                })}
            </div>
            <ul className="px-4 pt-2 pb-3 sm:px-5">
                {checking.checks.map((check) => (
                    <Row key={check.name} check={check} still={still} />
                ))}
            </ul>
            <Notes checking={checking} terminal={terminal} lidOpen={lidOpen} battery={battery} />
        </section>
    );
}

function Row({ check, still }: { check: CheckSoFar; still: boolean }) {
    const { icon, circle } = looks[check.state];
    const now = check.state === 'running';
    return (
        <li className="flex items-center gap-3 py-1.5 text-sm" aria-current={now ? 'step' : undefined}>
            <span className={`flex size-6 shrink-0 items-center justify-center rounded-full ${circle}`}>
                {icon && (
                    <Icon
                        name={icon}
                        className={`size-3.5 ${now && !still ? 'motion-safe:animate-spin motion-safe:[animation-duration:3s]' : ''}`}
                    />
                )}
            </span>
            <span className={`min-w-0 flex-1 font-mono break-words ${now ? 'font-semibold' : ''}`}>{check.name}</span>
            <span
                className={`shrink-0 text-right tabular-nums ${
                    check.state === 'failed'
                        ? 'font-medium text-stop'
                        : check.late
                          ? 'rounded bg-amber/20 px-1.5 font-medium'
                          : 'text-muted'
                }`}
            >
                {time(check)}
            </span>
        </li>
    );
}

function Notes({
    checking,
    terminal,
    lidOpen,
    battery,
}: {
    checking: Checking;
    terminal: boolean;
    lidOpen: boolean;
    battery: number | null;
}) {
    const { silent_seconds: silent, asleep_seconds: asleep, worker } = checking;
    const here = worker === null;
    const fresh = isFresh(checking);
    if (silent === null && asleep === 0 && !fresh && !(here && (terminal || lidOpen))) return null;
    return (
        <ul className="space-y-2 border-t border-rule bg-paper/50 px-4 py-3 text-sm sm:px-5">
            {silent !== null && (
                <NoteLine icon="warning" amber>
                    If the computer just woke up, they go on in a moment. If the program that ran them has ended,
                    Tollgate starts them again within a few minutes, as long as it is running.
                </NoteLine>
            )}
            {silent === null && asleep > 0 && (
                <NoteLine icon="moon" amber>
                    The computer slept for {lasting(asleep)}, and the checks stood still. They go on now.
                </NoteLine>
            )}
            {here && battery !== null && <OnBattery percent={battery} what="the checks stop" />}
            {fresh && (
                <NoteLine icon="clock">
                    Once each check has passed here one time, Tollgate can say how long is left.
                </NoteLine>
            )}
            {silent === null && here && terminal && (
                <NoteLine icon="terminal">
                    You can close the terminal you handed the change over in. The checks go on without it.
                </NoteLine>
            )}
            {here && lidOpen && <LidOpen what="the checks stand" />}
        </ul>
    );
}

/** What nobody but the person at the computer can do for a run that works on it. */
export function LidOpen({ what }: { what: string }) {
    return (
        <NoteLine icon="moon">
            Tollgate keeps its Mac awake meanwhile. Leave the lid open: a closed Mac sleeps, and {what} still until you
            open it.
        </NoteLine>
    );
}

/** The same for its battery, drawn as full as it is. */
export function OnBattery({ percent, what }: { percent: number; what: string }) {
    const low = isLow(percent);
    return (
        <li className="flex gap-2.5">
            <svg viewBox="0 0 24 24" className="mt-0.5 size-4 shrink-0 text-ink" aria-hidden="true">
                <rect x="1" y="6" width="19" height="12" rx="3" fill="none" stroke="currentColor" strokeWidth="2" />
                <path d="M23 10v4" stroke="currentColor" strokeWidth="2" strokeLinecap="round" />
                <rect
                    x="3.5"
                    y="8.5"
                    width={Math.max(1.5, (14 * percent) / 100)}
                    height="7"
                    rx="1"
                    className={low ? 'fill-stop' : 'fill-sign'}
                />
            </svg>
            <span className={low ? 'font-medium' : 'text-muted'}>{onBattery(percent, what)}</span>
        </li>
    );
}

function NoteLine({ icon, amber = false, children }: { icon: IconName; amber?: boolean; children: ReactNode }) {
    return (
        <li className="flex gap-2.5">
            <Icon name={icon} className={`mt-0.5 size-4 shrink-0 ${amber ? 'text-ink' : 'text-muted'}`} />
            <span className={amber ? 'font-medium' : 'text-muted'}>{children}</span>
        </li>
    );
}
