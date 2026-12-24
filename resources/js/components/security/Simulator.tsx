import { type ReactNode, useEffect, useState } from 'react';

import { Icon, type IconName } from '../icons';
import { useStill } from '../map/drawing';
import { Meter, TopicTile } from './Points';
import { useTopicsOf } from './Picker';
import { type Point, type Topic, points } from './types';

const examples = [
    'Add a login page',
    'Send a newsletter to all customers',
    'Let people upload a photo',
    'Let a super admin act as a customer',
];

/** How long the check takes for one point, and how long the agent works, in the picture. */
const POINT_MS = 260;
const WORK_MS = 1500;

/** Where the picture is: nothing started, the agent works, the change is checked, or you decide. */
type Stage = 'idle' | 'works' | 'checked' | 'you' | 'approved';

const stages: { key: Stage; icon: IconName; title: string; when: string }[] = [
    { key: 'works', icon: 'build', title: 'The agent gets the list', when: 'Before the work' },
    { key: 'checked', icon: 'helper', title: 'Another agent goes through it', when: 'After the work' },
    { key: 'you', icon: 'check', title: 'You look at what is open', when: 'Before you approve' },
];
const order: Stage[] = ['idle', 'works', 'checked', 'you', 'approved'];

/** Type a task and see which lists it brings, and what happens with them. Nothing here starts a run. */
export function Simulator({ lists }: { lists: Topic[] }) {
    const still = useStill();
    const [text, setText] = useState(examples[0]);
    const [stage, setStage] = useState<Stage>('idle');
    /** How many points the check went through so far. */
    const [done, setDone] = useState(0);
    /** Whether the agent was sent back and fixed what was open. */
    const [fixed, setFixed] = useState(false);
    const [looked, setLooked] = useState(false);
    const found = useTopicsOf(text);
    const topics = lists.filter((list) => found.has(list.key));
    const topic = topics[0];
    // Something is missed the first time round, so there is something to look at.
    const missed = topic?.points[1];
    const total = topic?.points.length ?? 0;

    useEffect(() => {
        if (stage !== 'works' && stage !== 'checked') return;
        const next = () => {
            if (stage === 'works') setStage('checked');
            else if (done < total) setDone(done + 1);
            else setStage('you');
        };
        const wait = stage === 'works' ? WORK_MS : done < total ? (still ? 0 : POINT_MS) : 500;
        const timer = setTimeout(next, wait);
        return () => clearTimeout(timer);
    }, [stage, done, total, still]);

    const restart = (to: Stage, isFixed: boolean) => {
        setStage(to);
        setDone(0);
        setFixed(isFixed);
        setLooked(false);
    };
    const write = (task: string) => {
        setText(task);
        restart('idle', false);
    };
    const at = order.indexOf(stage);
    const seen: Point[] = (topic?.points ?? []).map((point, index) => ({
        ...point,
        state: index >= done ? null : point === missed && !fixed ? 'open' : 'met',
    }));
    const open = missed && !fixed ? missed : null;

    return (
        <section
            aria-label="What happens with a task"
            className="@container mb-10 overflow-hidden rounded-2xl border border-rule bg-white shadow-sm"
        >
            <div className="border-b border-rule bg-paper/50 p-4 sm:p-5">
                <label htmlFor="simulated" className="mb-1.5 block text-sm font-medium">
                    Try it: write a task and see what happens
                </label>
                <div className="flex flex-wrap gap-2">
                    <input
                        id="simulated"
                        value={text}
                        maxLength={300}
                        onChange={(event) => write(event.target.value)}
                        className="h-11 min-w-0 flex-1 basis-64 rounded-lg border border-rule bg-white px-3 text-sm"
                    />
                    <button
                        type="button"
                        disabled={!topic || stage === 'works' || stage === 'checked'}
                        onClick={() => restart('works', false)}
                        className="flex min-h-11 items-center gap-2 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                    >
                        <Icon name={stage === 'idle' ? 'runs' : 'retry'} className="size-4" />
                        {stage === 'idle' ? 'Play it' : 'Play again'}
                    </button>
                </div>
                <div className="mt-2 flex flex-wrap gap-1.5">
                    {examples.map((example) => (
                        <button
                            key={example}
                            type="button"
                            aria-pressed={example === text}
                            onClick={() => write(example)}
                            className={`min-h-9 rounded-full border px-3 text-left text-xs ${
                                example === text
                                    ? 'border-sign bg-tint font-medium text-sign'
                                    : 'border-rule bg-white text-muted hover:text-ink'
                            }`}
                        >
                            {example}
                        </button>
                    ))}
                </div>
            </div>
            <ol className="grid gap-px bg-rule @3xl:grid-cols-3">
                <Station {...stages[0]} here={stage === 'works'} passed={at > 1}>
                    {topics.length > 0 ? (
                        <>
                            <ul className="space-y-2">
                                {topics.map((list) => (
                                    <li key={list.key} className="flex items-center gap-2.5 text-sm">
                                        <TopicTile topic={list.key} on={stage === 'works'} />
                                        <span className="min-w-0">
                                            <span className="block font-medium">{list.name}</span>
                                            <span className="block text-xs text-muted">
                                                {points(list.points.length)}, because of “{found.get(list.key)}”
                                            </span>
                                        </span>
                                    </li>
                                ))}
                            </ul>
                            {fixed && (
                                <p className="mt-2 rounded-lg bg-amber/15 px-3 py-2 text-xs">
                                    Sent back with your note: {missed?.title}.
                                </p>
                            )}
                        </>
                    ) : (
                        <p className="text-sm text-muted">
                            {text.trim()
                                ? 'This touches none of the lists, so it goes on as any other task. If the change turns out to touch one, it is still checked.'
                                : 'Write a task above.'}
                        </p>
                    )}
                </Station>
                <Station {...stages[1]} here={stage === 'checked'} passed={at > 2}>
                    {topic && at >= 2 ? (
                        <>
                            <Meter points={seen} />
                            <ul className="mt-3 space-y-1.5 text-xs">
                                {seen.map((point) => (
                                    <li
                                        key={point.key}
                                        className={`flex items-center gap-2 transition-opacity ${point.state ? '' : 'opacity-40'}`}
                                    >
                                        <span
                                            className={`flex size-4 shrink-0 items-center justify-center rounded-full ${
                                                point.state === 'open'
                                                    ? 'bg-stop text-white'
                                                    : point.state
                                                      ? 'bg-sign text-white'
                                                      : 'border border-rule'
                                            }`}
                                        >
                                            {point.state && (
                                                <Icon
                                                    name={point.state === 'open' ? 'close' : 'check'}
                                                    className="size-2.5"
                                                />
                                            )}
                                        </span>
                                        <span className={point.state === 'open' ? 'font-medium text-stop' : ''}>
                                            {point.title}
                                            {point.state === 'open' && <span className="sr-only">: open</span>}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        </>
                    ) : (
                        <p className="text-sm text-muted">
                            It can only read. For each point it says whether the change meets it, and where it doesn’t.
                        </p>
                    )}
                </Station>
                <Station {...stages[2]} here={stage === 'you'} passed={stage === 'approved'} you>
                    {stage === 'approved' ? (
                        <p className="text-sm font-medium">
                            Approved. Exactly this change is delivered, and the record keeps what you looked at.
                        </p>
                    ) : stage === 'you' ? (
                        open ? (
                            <div className="text-sm">
                                <label className="flex cursor-pointer items-start gap-2 rounded-lg border border-amber/60 bg-amber/10 p-2.5">
                                    <input
                                        type="checkbox"
                                        checked={looked}
                                        onChange={(event) => setLooked(event.target.checked)}
                                        className="mt-0.5 size-4 shrink-0"
                                    />
                                    <span>I looked at: {open.title}</span>
                                </label>
                                <div className="mt-3 flex flex-wrap gap-2">
                                    <button
                                        type="button"
                                        onClick={() => restart('works', true)}
                                        className="flex min-h-10 items-center gap-1.5 rounded-lg border border-sign px-3 font-medium text-sign hover:bg-tint"
                                    >
                                        <Icon name="reverted" className="size-4" />
                                        Have it fixed
                                    </button>
                                    <button
                                        type="button"
                                        disabled={!looked}
                                        onClick={() => setStage('approved')}
                                        className="min-h-10 rounded-lg bg-sign px-3 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                                    >
                                        Approve anyway
                                    </button>
                                </div>
                            </div>
                        ) : (
                            <div className="text-sm">
                                <p>Nothing is open any more.</p>
                                <button
                                    type="button"
                                    onClick={() => setStage('approved')}
                                    className="mt-3 min-h-10 rounded-lg bg-sign px-3 font-medium text-white hover:bg-sign-deep"
                                >
                                    Approve
                                </button>
                            </div>
                        )
                    ) : (
                        <p className="text-sm text-muted">
                            You tick each open point before you can approve, or send the change back to have it fixed.
                        </p>
                    )}
                </Station>
            </ol>
            <p className="border-t border-rule bg-paper/50 px-4 py-2 text-xs text-muted sm:px-5">
                This is only a picture. It starts nothing.
            </p>
        </section>
    );
}

function Station({
    icon,
    title,
    when,
    here,
    passed,
    you = false,
    children,
}: {
    icon: IconName;
    title: string;
    when: string;
    here: boolean;
    passed: boolean;
    you?: boolean;
    children: ReactNode;
}) {
    const look = here
        ? you
            ? 'border-amber bg-amber text-ink ring-4 ring-amber/30'
            : 'border-live bg-sign text-white ring-4 ring-live/30'
        : passed
          ? 'border-sign bg-tint text-sign'
          : 'border-rule bg-white text-sign';
    return (
        <li aria-current={here ? 'step' : undefined} className="min-w-0 bg-white p-4 sm:p-5">
            <div className="mb-3 flex items-center gap-3">
                <span
                    aria-hidden="true"
                    className={`flex size-10 shrink-0 items-center justify-center rounded-full border-2 transition-colors duration-500 ${look}`}
                >
                    <Icon name={passed ? 'check' : icon} className="size-5" />
                </span>
                <span>
                    <span className="block text-xs text-muted">{when}</span>
                    <span className="block text-sm font-semibold">{title}</span>
                </span>
            </div>
            {children}
        </li>
    );
}
