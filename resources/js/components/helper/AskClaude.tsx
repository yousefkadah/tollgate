import { Form } from '@inertiajs/react';
import { useState } from 'react';

import { copyText } from '../copy';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { type StepperItem, Stepper } from '../progress';
import { type Ask, command } from './asks';
import { type ClaudeCode, load, pick, setCopied } from './store';

/** How far a question to Claude Code has got. */
function steps(copied: boolean, reading: string | null): StepperItem[] {
    const asked = copied || reading !== null;
    return [
        { label: 'Copy', detail: 'your question', state: asked ? 'done' : 'current', icon: 'copy' },
        {
            label: 'Paste it',
            detail: 'in Claude Code',
            state: reading ? 'done' : asked ? 'current' : 'waiting',
            icon: 'terminal',
        },
        {
            label: 'Read it here',
            detail: reading ? 'soon' : 'in this panel',
            state: reading ? 'current' : 'waiting',
        },
    ];
}

/** Asking the person's own Claude Code: what to type there, and how far the answer has got. */
export default function AskClaude({
    claude,
    question,
    copied,
    asks,
    short,
    close,
}: {
    claude: ClaudeCode;
    question: string | null;
    copied: boolean;
    asks: Ask[];
    /** Whether there are answers to read above it, which need the room more. */
    short: boolean;
    /** Goes back to the chat, where there is one. */
    close?: () => void;
}) {
    const { skill, reading } = claude;
    const typed = command(question ?? '');
    const [failed, setFailed] = useState(false);
    const copy = async () => {
        const done = await copyText(typed);
        setFailed(!done);
        if (done) setCopied();
    };
    return (
        <div>
            <p className="mb-3 flex items-center gap-2 text-sm font-medium">
                <Logo service="claude" name="" bare size="size-5" />
                Ask your Claude Code
                {close && (
                    <button
                        type="button"
                        onClick={close}
                        className="ml-auto text-xs font-normal text-sign hover:underline"
                    >
                        Back to the chat
                    </button>
                )}
            </p>
            {skill !== 'ready' ? (
                <div className="rounded-xl bg-tint/70 p-3.5 text-sm">
                    <p className="text-muted">
                        {skill === 'different'
                            ? 'Its Tollgate skills are from another version, or one is missing.'
                            : 'It works on the plan you have. Give it two pages of instructions once, saved with your own skills.'}
                    </p>
                    <Form
                        action="/claude-skill"
                        method="post"
                        options={{ preserveScroll: true, preserveState: true }}
                        onSuccess={() => void load()}
                    >
                        {({ processing }) => (
                            <button
                                type="submit"
                                disabled={processing}
                                className="mt-3 flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                            >
                                <Icon name="plus" />
                                {skill === 'different' ? 'Update the skills' : 'Add the skills'}
                            </button>
                        )}
                    </Form>
                </div>
            ) : (
                <>
                    {asks.length > 0 && (
                        <div
                            className={`mb-3 flex gap-2 ${short ? '-mx-4 [scrollbar-width:none] overflow-x-auto px-4' : 'flex-wrap'}`}
                        >
                            {asks.map((ask) => {
                                const words = ask.typed ?? ask.says;
                                return (
                                    <button
                                        key={ask.says}
                                        type="button"
                                        aria-pressed={question === words}
                                        onClick={() => pick(words)}
                                        className={`shrink-0 rounded-full border px-3 py-1.5 text-left text-xs hover:border-sign hover:text-sign ${question === words ? 'border-sign bg-tint text-sign' : 'border-rule'}`}
                                    >
                                        {ask.says}
                                    </button>
                                );
                            })}
                        </div>
                    )}
                    <div className="overflow-hidden rounded-xl bg-ink text-white">
                        <label htmlFor="claude-question" className="sr-only">
                            What to ask Claude Code
                        </label>
                        <div className="flex items-start gap-1.5 px-3.5 pt-3 font-mono text-sm">
                            <span className="py-0.5 text-live">/tollgate</span>
                            <textarea
                                id="claude-question"
                                rows={2}
                                value={question ?? ''}
                                maxLength={1000}
                                onChange={(event) => pick(event.target.value)}
                                placeholder="ask it anything"
                                className="min-w-0 flex-1 resize-none bg-transparent py-0.5 text-white outline-none placeholder:text-white/50"
                            />
                        </div>
                        <button
                            type="button"
                            onClick={() => void copy()}
                            className="flex w-full items-center justify-center gap-1.5 bg-sign px-4 py-2.5 text-sm font-medium hover:bg-sign-deep"
                        >
                            <Icon name={copied ? 'check' : 'copy'} className="size-4" />
                            {copied ? 'Copied. Paste it in Claude Code' : 'Copy for Claude Code'}
                        </button>
                    </div>
                    {failed && (
                        <p role="alert" className="mt-2 text-xs text-muted">
                            This browser doesn&apos;t let Tollgate copy. Type this in Claude Code instead:{' '}
                            <code className="font-mono text-ink select-all">{typed}</code>
                        </p>
                    )}
                    {(!short || copied || reading) && (
                        <div className="mt-4">
                            <Stepper items={steps(copied, reading)} />
                        </div>
                    )}
                </>
            )}
        </div>
    );
}
