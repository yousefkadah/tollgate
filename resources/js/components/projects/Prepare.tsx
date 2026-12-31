import { Form } from '@inertiajs/react';
import type { ReactNode } from 'react';

import CommandBox from '../CommandBox';
import { Icon } from '../icons';
import { Logo } from '../logos';

/** Whether the person's Claude Code has the skill that prepares projects. */
export type Skill = 'missing' | 'different' | 'ready';

/** How to have Claude Code read many projects from a terminal, as two steps. */
export function Prepare({
    skill,
    open,
    onePress,
}: {
    skill: Skill;
    open: boolean;
    /** Whether the page that adds one project sends Claude Code off by itself. */
    onePress: boolean;
}) {
    const ready = skill === 'ready';
    return (
        <details
            id="prepare"
            open={open}
            className="group mb-6 rounded-xl border border-sign/30 bg-tint p-5 [&_summary::-webkit-details-marker]:hidden"
        >
            <summary className="flex cursor-pointer list-none items-center gap-3">
                <Logo service="claude" name="Claude Code" bare size="size-6" />
                <span className="min-w-0 flex-1">
                    <span className="block font-medium">
                        {onePress
                            ? 'Have several projects? Prepare them all at once'
                            : 'Let your Claude Code prepare your projects'}
                    </span>
                    <span className="block text-sm text-muted">
                        {onePress
                            ? 'Your Claude Code reads them together in your terminal, and finds out how they use each other. For one project, press Add a project instead.'
                            : 'It reads them, finds the right checks and tries them in the sandbox. You read the result here and add it.'}
                    </span>
                </span>
                <Icon name="arrow" className="size-5 shrink-0 text-sign transition-transform group-open:rotate-90" />
            </summary>
            <ol className="mt-5 grid gap-4 md:grid-cols-2">
                <Step number={1} title="Give Claude Code the skills" done={ready}>
                    {ready ? (
                        <p className="text-sm text-muted">Your Claude Code on this computer has them.</p>
                    ) : (
                        <>
                            <p className="mb-3 text-sm text-muted">
                                {skill === 'different'
                                    ? 'Its skills are from another version of Tollgate, or one is missing.'
                                    : 'Two pages of instructions, saved with your own skills. One prepares projects and only reads them. The other helps you on every page.'}
                            </p>
                            <Form action="/claude-skill" method="post" options={{ preserveScroll: true }}>
                                {({ processing }) => (
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                                    >
                                        <Icon name="plus" />
                                        {skill === 'different' ? 'Update the skills' : 'Add the skills'}
                                    </button>
                                )}
                            </Form>
                        </>
                    )}
                </Step>
                <Step number={2} title="Start it where your projects are">
                    <p className="mb-3 text-sm text-muted">
                        Open Claude Code in the folder that holds them, one project or many, and type:
                    </p>
                    <CommandBox command="/add-to-tollgate" />
                </Step>
            </ol>
        </details>
    );
}

function Step({
    number,
    title,
    done = false,
    children,
}: {
    number: number;
    title: string;
    done?: boolean;
    children: ReactNode;
}) {
    return (
        <li className="flex min-w-0 gap-3 rounded-lg bg-white p-4">
            <Mark done={done} number={number} />
            <div className="min-w-0 flex-1">
                <h3 className="mb-1 font-medium">{title}</h3>
                {children}
            </div>
        </li>
    );
}

/** A step's number, or a check once it is done. */
export function Mark({ done, number }: { done: boolean; number: number }) {
    return (
        <span
            className={`flex size-8 shrink-0 items-center justify-center rounded-full text-sm font-semibold ${done ? 'bg-sign text-white' : 'border-2 border-sign bg-white text-sign'}`}
        >
            {done ? <Icon name="check" className="size-4" /> : number}
        </span>
    );
}
