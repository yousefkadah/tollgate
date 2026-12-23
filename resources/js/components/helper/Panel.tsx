import { Link, usePage } from '@inertiajs/react';
import { type KeyboardEvent, useEffect, useRef } from 'react';

import type { Guide, SharedProps } from '../../types';
import { GuideBar, GuideSteps, NextStep } from '../guide';
import { Icon } from '../icons';
import { Logo } from '../logos';
import AskClaude from './AskClaude';
import DraftCard from './DraftCard';
import { type Ask, asksOn } from './asks';
import {
    type HelperMessage,
    ask,
    askThis,
    beginAs,
    leaveDraft,
    load,
    pick,
    setOpen,
    setText,
    startOver,
    useHelper,
} from './store';

/** What to ask while Tollgate is being set up, by the step that comes next. */
const starters: Record<string, Ask[]> = {
    ai: [{ says: 'Which AI should I connect?' }, { says: 'What does Tollgate do?' }],
    project: [{ says: 'Add a project from my computer' }, { says: 'Connect my GitHub' }],
    run: [{ says: 'Help me write a first task' }, { says: 'What may agents not touch?' }],
    approval: [{ says: 'What should I check before I approve?' }, { says: 'What happens when I approve?' }],
};

/** How often to look for what Claude Code handed in: while it reads, and otherwise. */
const SOON_MS = 2000;
const LATER_MS = 6000;

/** What the model wrote, as plain words: paragraphs, lists, `code` and **bold**, and nothing it can click. */
function Words({ text }: { text: string }) {
    const inline = (line: string) =>
        line.split(/(`[^`]+`|\*\*[^*]+\*\*)/).map((part, index) =>
            part.startsWith('`') && part.length > 2 ? (
                <code key={index} className="rounded bg-ink/5 px-1 py-0.5 font-mono text-[0.85em] break-words">
                    {part.slice(1, -1)}
                </code>
            ) : part.startsWith('**') && part.length > 4 ? (
                <strong key={index}>{part.slice(2, -2)}</strong>
            ) : (
                part
            ),
        );
    return (
        <div className="space-y-2">
            {text.split(/\n{2,}/).map((block, index) => (
                <p key={index} className="break-words whitespace-pre-wrap">
                    {inline(block.replace(/^[-*] /gm, '• '))}
                </p>
            ))}
        </div>
    );
}

function Message({ message }: { message: HelperMessage }) {
    if (message.from_person) {
        return (
            <li className="ml-10 self-end rounded-2xl rounded-br-md bg-sign px-3.5 py-2.5 text-sm break-words whitespace-pre-wrap text-white">
                <span className="sr-only">You: </span>
                {message.text}
            </li>
        );
    }
    return (
        <li className="mr-6 text-sm">
            {message.by_claude_code ? (
                <p className="mb-1.5 flex items-center gap-1.5 px-1 text-xs text-muted">
                    <Logo service="claude" name="" bare size="size-3.5" />
                    Your Claude Code
                </p>
            ) : (
                <span className="sr-only">Helper: </span>
            )}
            <div className="rounded-2xl rounded-bl-md bg-white px-3.5 py-2.5 shadow-sm ring-1 ring-rule">
                <Words text={message.text} />
            </div>
            {message.draft && <DraftCard draft={message.draft} />}
            {message.refused && (
                <div className="mt-2 rounded-xl bg-amber/10 px-3.5 py-3 text-xs ring-1 ring-amber/50">
                    <p className="font-medium">Tollgate held that form back</p>
                    <p className="mt-0.5 text-muted">Nothing changed. Say it again with the details it needs.</p>
                    <details className="mt-2">
                        <summary className="cursor-pointer text-sign">What Tollgate told the AI</summary>
                        <p className="mt-1.5 text-muted">{message.refused}</p>
                    </details>
                </div>
            )}
        </li>
    );
}

function Thinking({ says }: { says?: string }) {
    return (
        <li className="mr-6 flex w-fit items-center gap-1.5 rounded-2xl rounded-bl-md bg-white px-4 py-3.5 shadow-sm ring-1 ring-rule">
            {says ? <span className="mr-1 text-sm">{says}</span> : <span className="sr-only">The AI is answering</span>}
            {[0, 150, 300].map((delay) => (
                <span
                    key={delay}
                    aria-hidden="true"
                    style={{ animationDelay: `${delay}ms` }}
                    className="size-1.5 animate-bounce rounded-full bg-live motion-reduce:animate-none"
                />
            ))}
        </li>
    );
}

/** How far the setup is. Whole while there is no conversation yet, and one line after. */
function Progress({ guide, small }: { guide: Guide; small: boolean }) {
    const next = guide.steps.find((step) => step.state === 'current');
    return (
        <details open={!small} key={String(small)} className="group rounded-xl bg-white p-4 shadow-sm ring-1 ring-rule">
            <summary className="cursor-pointer list-none">
                <span className="mb-2 flex items-baseline justify-between gap-3 text-sm">
                    <span className="min-w-0 truncate">
                        <span className="font-semibold group-open:hidden">Next: {next?.title}</span>
                        <span className="hidden font-semibold group-open:inline">Set up Tollgate</span>
                    </span>
                    <span className="shrink-0 text-xs text-muted tabular-nums">
                        {guide.done} of {guide.of} done
                    </span>
                </span>
                <GuideBar guide={guide} />
            </summary>
            <div className="mt-4">
                <NextStep guide={guide} />
                <div className="mt-5 border-t border-rule pt-4">
                    <GuideSteps guide={guide} />
                </div>
            </div>
        </details>
    );
}

/** The AI that helps on every page: a button in the corner, and the conversation it opens. */
export default function HelperPanel() {
    const page = usePage<SharedProps & { errors?: Record<string, string> }>();
    const { auth, guide, errors } = page.props;
    const { user, open, loaded, messages, problem, claude, question, copied, unread, asking, error, text } =
        useHelper();
    const end = useRef<HTMLDivElement>(null);
    const input = useRef<HTMLTextAreaElement>(null);
    const me = auth.user?.id;

    useEffect(() => {
        if (me !== undefined) beginAs(me);
    }, [me]);
    // Each page may have changed whether the helper can answer, such as by connecting an AI.
    useEffect(() => {
        if (open && user === me) void load();
    }, [open, user, me, page.url]);
    useEffect(() => leaveDraft(page.url), [page.url]);
    // The address Claude Code gives leads to the answer, not only to its page.
    useEffect(() => {
        if (new URLSearchParams(window.location.search).get('ask') === 'open') setOpen(true);
    }, []);
    // Claude Code hands its answer in from a terminal, so nothing here is told.
    const reading = claude?.reading ?? null;
    const looks = claude?.skill === 'ready' && (open || copied);
    useEffect(() => {
        if (!looks) return;
        const again = () => document.visibilityState === 'visible' && void load(true);
        const timer = setInterval(again, reading || copied ? SOON_MS : LATER_MS);
        return () => clearInterval(timer);
    }, [looks, reading, copied]);
    useEffect(() => {
        if (open && (messages.length > 0 || asking || reading)) end.current?.scrollIntoView({ block: 'end' });
    }, [open, messages.length, asking, reading, error]);
    useEffect(() => {
        if (open) input.current?.focus({ preventScroll: true });
    }, [open]);

    if (!open) {
        return (
            <button
                type="button"
                onClick={() => setOpen(true)}
                className="fixed right-4 bottom-4 z-30 flex items-center gap-2 rounded-full bg-sign p-3.5 text-sm font-medium text-white shadow-lg hover:bg-sign-deep sm:right-5 sm:bottom-5 sm:py-3 sm:pr-5 sm:pl-4"
            >
                <Icon name="helper" className="size-5" />
                <span className="sr-only sm:not-sr-only">{unread > 0 ? 'Claude answered' : 'Ask AI'}</span>
                {unread > 0 && (
                    <span className="absolute -top-1 -right-1 flex size-5 items-center justify-center rounded-full bg-amber text-xs font-semibold text-ink">
                        {unread}
                    </span>
                )}
            </button>
        );
    }

    const refused = Object.keys(errors ?? {}).length > 0;
    const next = guide?.steps.find((step) => step.state === 'current')?.key ?? '';
    const own = asksOn(page.component, page.props, claude !== null);
    const more = (starters[next] ?? []).filter((one) => own.every((ask) => ask.says !== one.says));
    const asks: Ask[] = refused ? [{ says: 'Why was that refused?' }] : [...own, ...more].slice(0, 4);
    const quiet = messages.length === 0 && !asking && !reading;
    // Without a chat, their own Claude Code is the one to ask.
    const toClaude = claude !== null && (problem !== null || question !== null);
    // The home page shows the whole guide itself.
    const small = !quiet || page.component === 'Dashboard';
    const send = (question: string) => void ask(question, page.url, errors ?? {});
    const typed = (event: KeyboardEvent<HTMLTextAreaElement>) => {
        if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            send(text);
        }
    };

    return (
        <aside
            aria-label="Ask AI"
            onKeyDown={(event) => event.key === 'Escape' && setOpen(false)}
            className="fixed inset-0 z-40 flex flex-col bg-paper lg:left-auto lg:w-96 lg:border-l lg:border-rule lg:shadow-xl"
        >
            <header className="flex items-center gap-2.5 border-b border-rule bg-white px-4 py-3">
                <span className="flex size-8 items-center justify-center rounded-full bg-sign text-white">
                    <Icon name="helper" />
                </span>
                <h2 className="font-semibold">Ask AI</h2>
                {messages.length > 0 && !asking && (
                    <button
                        type="button"
                        onClick={() => void startOver()}
                        className="ml-auto flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs text-muted hover:bg-paper hover:text-ink"
                    >
                        <Icon name="retry" className="size-3.5" />
                        Start over
                    </button>
                )}
                <button
                    type="button"
                    onClick={() => setOpen(false)}
                    className={`rounded-md p-1.5 text-muted hover:bg-paper hover:text-ink ${messages.length > 0 && !asking ? '' : 'ml-auto'}`}
                >
                    <Icon name="close" className="size-5" />
                    <span className="sr-only">Close</span>
                </button>
            </header>

            <div className="flex-1 overflow-y-auto overscroll-contain px-4 py-4">
                {guide && <Progress guide={guide} small={small} />}
                {quiet && (small || !guide) && (
                    <p className="mt-4 px-1 text-sm text-muted">
                        Ask about this page, or say what you want. The AI answers here and fills in forms. You read them
                        and send them.
                    </p>
                )}
                <ul className="mt-4 flex flex-col gap-3" aria-live="polite">
                    {messages.map((message) => (
                        <Message key={message.id} message={message} />
                    ))}
                    {asking && (
                        <>
                            <Message
                                message={{
                                    id: 0,
                                    from_person: true,
                                    by_claude_code: false,
                                    text: asking,
                                    draft: null,
                                    refused: null,
                                }}
                            />
                            <Thinking />
                        </>
                    )}
                    {reading && <Thinking says={`Claude Code is reading ${reading}`} />}
                </ul>
                <div ref={end} />
            </div>

            <footer className="border-t border-rule bg-white p-4">
                {toClaude ? (
                    <AskClaude
                        claude={claude}
                        question={question}
                        copied={copied}
                        asks={asks}
                        short={messages.length > 0}
                        close={problem === null ? () => pick(null) : undefined}
                    />
                ) : problem ? (
                    <div className="rounded-xl bg-amber/10 p-3.5 text-sm ring-1 ring-amber/50">
                        <p className="font-medium">The chat needs an AI</p>
                        <p className="mt-0.5 text-muted">{problem}</p>
                        <Link
                            href="/accounts"
                            className="mt-3 inline-flex items-center gap-2 rounded-lg border border-rule bg-white px-3 py-1.5 font-medium text-sign hover:border-sign"
                        >
                            <Icon name="key" />
                            Your accounts
                        </Link>
                    </div>
                ) : (
                    <>
                        {error && (
                            <p role="alert" className="mb-3 rounded-lg bg-stop/10 px-3 py-2 text-sm text-stop">
                                {error}
                            </p>
                        )}
                        {(quiet || refused) && !asking && (
                            <div className="mb-3 flex flex-wrap gap-2">
                                {asks.map((one) => (
                                    <button
                                        key={one.says}
                                        type="button"
                                        disabled={!loaded}
                                        onClick={() => void askThis(one, page.url, errors ?? {})}
                                        className="rounded-full border border-rule px-3 py-1.5 text-left text-xs hover:border-sign hover:text-sign disabled:opacity-60"
                                    >
                                        {one.says}
                                    </button>
                                ))}
                            </div>
                        )}
                        <form
                            onSubmit={(event) => {
                                event.preventDefault();
                                send(text);
                            }}
                            className="flex items-end gap-2 rounded-xl border border-rule bg-white p-2 focus-within:border-sign"
                        >
                            <label htmlFor="helper-text" className="sr-only">
                                What do you want to know or do?
                            </label>
                            <textarea
                                id="helper-text"
                                ref={input}
                                rows={2}
                                value={text}
                                maxLength={4000}
                                onChange={(event) => setText(event.target.value)}
                                onKeyDown={typed}
                                placeholder="Ask, or say what you want"
                                className="max-h-40 min-w-0 flex-1 resize-none bg-transparent px-1.5 py-1 text-base outline-none sm:text-sm"
                            />
                            <button
                                type="submit"
                                disabled={!text.trim() || asking !== null || !loaded}
                                className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-sign text-white hover:bg-sign-deep disabled:opacity-40"
                            >
                                <Icon name="send" className="size-5" />
                                <span className="sr-only">Send</span>
                            </button>
                        </form>
                    </>
                )}
                <p className="mt-2.5 text-xs text-muted">
                    {toClaude ? (
                        'It reads what your rules allow and never sees a token. It can’t approve, save or start anything.'
                    ) : (
                        <>
                            It sees how Tollgate is set up, never your code or tokens. Paste tokens only into their
                            form.
                            {claude && !problem && (
                                <button
                                    type="button"
                                    onClick={() => pick('')}
                                    className="ml-1 text-sign hover:underline"
                                >
                                    Ask your Claude Code instead
                                </button>
                            )}
                        </>
                    )}
                </p>
            </footer>
        </aside>
    );
}
