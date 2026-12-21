import { Link } from '@inertiajs/react';

import type { Guide, GuideStep } from '../types';
import { setOpen, useHelper } from './helper/store';
import { Icon, type IconName } from './icons';

const icons: Record<GuideStep['key'], IconName> = {
    account: 'people',
    ai: 'models',
    code_host: 'integrations',
    project: 'folder',
    run: 'runs',
    approval: 'check',
};

/** How far the setup is: a piece of the bar for each step that counts. */
export function GuideBar({ guide }: { guide: Guide }) {
    const counted = guide.steps.filter((step) => !step.optional);
    return (
        <div
            role="progressbar"
            aria-label="Setup"
            aria-valuemin={0}
            aria-valuemax={guide.of}
            aria-valuenow={guide.done}
            className="flex gap-1"
        >
            {counted.map((step) => (
                <span
                    key={step.key}
                    title={step.title}
                    className={`h-2 flex-1 rounded-full ${
                        step.state === 'done' ? 'bg-sign' : step.state === 'current' ? 'bg-live/60' : 'bg-rule/70'
                    }`}
                />
            ))}
        </div>
    );
}

function Mark({ step }: { step: GuideStep }) {
    const look = {
        done: 'bg-sign text-white',
        current: 'bg-white text-sign ring-2 ring-sign',
        waiting: 'bg-white text-muted ring-1 ring-rule',
    }[step.state];
    return (
        <span
            className={`relative z-10 flex size-8 shrink-0 items-center justify-center rounded-full ${look}`}
            aria-hidden="true"
        >
            <Icon name={step.state === 'done' ? 'check' : icons[step.key]} className="size-4" />
        </span>
    );
}

const said = { done: 'Done', current: 'Next', waiting: 'Later' };

/** Every step from top to bottom, joined by a line. Steps to do are links to their page. */
export function GuideSteps({ guide }: { guide: Guide }) {
    return (
        <ol>
            {guide.steps.map((step, index) => {
                const words = (
                    <>
                        <Mark step={step} />
                        <span className="min-w-0 pt-1">
                            <span
                                className={`text-sm ${step.state === 'current' ? 'font-semibold' : step.state === 'done' ? 'text-muted' : 'font-medium'}`}
                            >
                                {step.title}
                                <span className="sr-only"> ({said[step.state]})</span>
                            </span>
                            {step.optional && step.state !== 'done' && (
                                <span className="ml-2 rounded-full bg-rule/50 px-2 py-0.5 text-xs text-muted">
                                    Optional
                                </span>
                            )}
                        </span>
                    </>
                );
                return (
                    <li key={step.key} className="relative">
                        {index < guide.steps.length - 1 && (
                            <span
                                aria-hidden="true"
                                className={`absolute top-8 bottom-0 left-4 w-0.5 -translate-x-1/2 ${step.state === 'done' ? 'bg-sign' : 'bg-rule'}`}
                            />
                        )}
                        {step.href && step.state !== 'done' ? (
                            <Link href={step.href} className="flex gap-3 pb-4 hover:text-sign">
                                {words}
                            </Link>
                        ) : (
                            <span className="flex gap-3 pb-4">{words}</span>
                        )}
                    </li>
                );
            })}
        </ol>
    );
}

/** The step to do now: what it is for, and the one button that does it. */
export function NextStep({ guide, children }: { guide: Guide; children?: React.ReactNode }) {
    const next = guide.steps.find((step) => step.state === 'current');
    if (!next) return null;
    return (
        <div>
            <p className="text-xs font-semibold tracking-wide text-live-deep uppercase">Do this next</p>
            <p className="mt-1 text-lg font-semibold">{next.title}</p>
            <p className="mt-1 text-sm text-muted">{next.note}</p>
            <div className="mt-4 flex flex-wrap items-center gap-3">
                {next.href && (
                    <Link
                        href={next.href}
                        className="flex items-center gap-2 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                    >
                        {next.action}
                        <Icon name="arrow" />
                    </Link>
                )}
                {children}
            </div>
        </div>
    );
}

/** The way from a new Tollgate to its first approved change, on the home page. */
export default function GuideCard({ guide, helper }: { guide: Guide; helper: boolean }) {
    const { open } = useHelper();
    return (
        <section aria-label="Set up Tollgate" className="mb-6 rounded-2xl border border-rule bg-white p-5 shadow-sm">
            <div className="mb-3 flex flex-wrap items-baseline justify-between gap-2">
                <h2 className="font-semibold">Set up Tollgate</h2>
                <p className="text-sm text-muted tabular-nums">
                    {guide.done} of {guide.of} done
                </p>
            </div>
            <GuideBar guide={guide} />
            <div className="mt-5 grid gap-6 md:grid-cols-[minmax(0,1fr)_minmax(0,1.3fr)]">
                <div className="order-2 md:order-1">
                    <GuideSteps guide={guide} />
                </div>
                <div className="order-1 self-start rounded-xl bg-tint/60 p-5 md:order-2">
                    <NextStep guide={guide}>
                        {helper && !open && (
                            <button
                                type="button"
                                onClick={() => setOpen(true)}
                                className="flex items-center gap-2 rounded-lg border border-rule bg-white px-4 py-2 text-sm hover:border-sign hover:text-sign"
                            >
                                <Icon name="helper" />
                                Help me with this
                            </button>
                        )}
                    </NextStep>
                </div>
            </div>
        </section>
    );
}
