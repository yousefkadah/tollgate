import { Form, Link, router, useForm } from '@inertiajs/react';
import { useState } from 'react';

import CommandBox from '../../components/CommandBox';
import Layout, { Section } from '../../components/Layout';
import { Icon } from '../../components/icons';
import { Logo } from '../../components/logos';
import { Stepper } from '../../components/progress';
import { OWN_PLAN, tokens, UsageBar } from '../../components/tokens';
import type { ModelRoute, StepState } from '../../types';

type Standing = 'not_connected' | 'sign_in_expired' | 'week_used' | 'ready';

interface ChatGpt {
    email: string | null;
    standing: Standing;
    connected_at: string | null;
    /** Why OpenAI last refused the plan, until a call works again. */
    notice: string | null;
    week_used: number;
    weekly_token_limit: number | null;
}

/** What a person's own Claude Code last said of its limits, and where they want it to stop. */
interface Claude {
    week_limit_percent: number | null;
    /** Null until Claude Code reports a week, and once that week is over. */
    week_used_percent: number | null;
    week_resets_at: string | null;
    five_hour_limit_percent: number | null;
    five_hour_used_percent: number | null;
    five_hour_resets_at: string | null;
    reported_at: string | null;
    /** Whether a share they set is reached, so runs on their computer stop. */
    stopped: boolean;
    /** The limit that is reached, by their share or because nothing is left. */
    reached: 'five_hours' | 'week' | null;
}

interface Place {
    id: number;
    name: string;
    /** Whether some project's rules allow it, and the organization's rules if this person may change them. */
    own_computer: { allowed: boolean; rule_set: number | null };
    /** The routes people's own plans pay for. */
    routes: ModelRoute[];
    can_add: boolean;
}

interface Day {
    day: string;
    tokens: number;
}

interface Props {
    chatgpt: ChatGpt | null;
    claude: Claude | null;
    /** Whether Tollgate can start Claude Code for this person, from the page of a run. */
    alone: boolean;
    /** What to type in a terminal to start a run there, where the rules allow it. */
    terminal: string | null;
    sign_in: { url: string; returns_here: boolean } | null;
    days: Day[];
    models: { slug: string; name: string }[];
    organizations: Place[];
}

const primary =
    'inline-flex items-center gap-2 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60';
const secondary =
    'inline-flex items-center gap-2 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm hover:bg-paper disabled:opacity-60';

export default function Index({ chatgpt, claude, alone, terminal, sign_in, days, models, organizations }: Props) {
    const standing = chatgpt?.standing ?? 'not_connected';
    const connected = standing === 'ready' || standing === 'week_used';
    const routed = organizations.filter((place) => place.routes.length > 0);
    const canRoute = organizations.filter((place) => place.can_add && place.routes.length === 0);

    return (
        <Layout title="Your accounts">
            <h1 className="mb-2 text-2xl font-semibold">Your accounts</h1>
            <p className="mb-6 max-w-3xl text-sm text-muted">
                Use a plan you already pay for instead of an API key. Only runs you start use it, and you decide how
                much of it they may take.
            </p>

            <ClaudePlan claude={claude} alone={alone} terminal={terminal} organizations={organizations} />

            <section className="rounded-2xl border border-rule bg-white shadow-sm" aria-labelledby="chatgpt">
                <header className="flex flex-wrap items-center gap-x-4 gap-y-3 border-b border-rule p-5">
                    <Logo service="openai" name="OpenAI" size="size-11" />
                    <div className="min-w-44 flex-1">
                        <h2 id="chatgpt" className="text-lg font-semibold">
                            ChatGPT plan
                        </h2>
                        <p className="text-sm break-words text-muted">
                            {connected && chatgpt?.email ? chatgpt.email : 'Runs Codex CLI on your own plan'}
                        </p>
                    </div>
                    <Pill standing={standing} />
                </header>

                <div className="border-b border-rule p-5">
                    <Stepper items={steps(standing, routed.length > 0)} />
                </div>

                {connected && chatgpt ? (
                    <Usage account={chatgpt} days={days} />
                ) : sign_in ? (
                    <FinishSignIn signIn={sign_in} />
                ) : (
                    <Connect expired={standing === 'sign_in_expired'} />
                )}
            </section>

            {connected && canRoute.length > 0 && (
                <div className="mt-8">
                    <Section title="Let Codex use it">
                        <ul className="grid gap-4">
                            {canRoute.map((place) => (
                                <li key={place.id}>
                                    <AddRoute place={place} models={models} named={organizations.length > 1} />
                                </li>
                            ))}
                        </ul>
                    </Section>
                </div>
            )}

            {routed.length > 0 && (
                <div className="mt-8">
                    <Section
                        title="Where it is used"
                        aside={
                            connected && (
                                <Link href="/runs/create" className={primary}>
                                    <Icon name="runs" className="size-3.5" />
                                    Start a run with Codex
                                </Link>
                            )
                        }
                    >
                        <ul className="grid gap-3 md:grid-cols-2">
                            {routed.flatMap((place) =>
                                place.routes.map((route) => (
                                    <li
                                        key={route.id}
                                        className="flex items-start gap-3 rounded-xl border border-rule bg-white p-4 text-sm shadow-sm"
                                    >
                                        <Logo service="openai" name="OpenAI" />
                                        <div className="min-w-0">
                                            <p className="font-medium">
                                                {place.name} · {route.name}
                                            </p>
                                            <p className="mt-0.5 text-muted">
                                                <code className="font-mono text-xs text-ink">{route.model}</code>, up to{' '}
                                                {tokens(route.run_token_limit ?? 0)} tokens a run, on code up to{' '}
                                                {route.max_data_class}
                                            </p>
                                        </div>
                                    </li>
                                )),
                            )}
                        </ul>
                    </Section>
                </div>
            )}

            {connected && canRoute.length === 0 && routed.length === 0 && (
                <p className="mt-6 rounded-xl border border-dashed border-rule bg-white p-4 text-sm text-muted">
                    Your plan is connected, but no organization you are in lets runs use it yet. A chief engineer can
                    add a route for it on the Models page.
                </p>
            )}
        </Layout>
    );
}

/** Claude Code on the person's own computer: allow it, start a run, and see the limits it reports. */
function ClaudePlan({
    claude,
    alone,
    terminal,
    organizations,
}: {
    claude: Claude | null;
    alone: boolean;
    terminal: string | null;
    organizations: Place[];
}) {
    const allowed = organizations.some((place) => place.own_computer.allowed);
    const mine = organizations.find((place) => place.own_computer.rule_set !== null);
    const limits = claude ? limitsOf(claude) : [];
    const [text, style, icon] = claude?.reached
        ? ([
              claude.reached === 'week' ? 'Weekly limit reached' : '5-hour limit reached',
              'bg-amber text-ink',
              'warning',
          ] as const)
        : allowed
          ? (['Ready', 'bg-good/60 text-ink', 'connected'] as const)
          : (['Not allowed yet', 'bg-rule/50 text-muted', 'lock'] as const);
    return (
        <section className="mb-6 rounded-2xl border border-rule bg-white shadow-sm" aria-labelledby="claude">
            <header className="flex flex-wrap items-center gap-x-4 gap-y-3 border-b border-rule p-5">
                <Logo service="claude" name="Claude" size="size-11" />
                <div className="min-w-44 flex-1">
                    <h2 id="claude" className="text-lg font-semibold">
                        Claude plan
                    </h2>
                    <p className="text-sm text-muted">Claude Code works on your own computer, signed in as you</p>
                </div>
                <span className={`flex items-center gap-1.5 rounded-full px-3 py-1 text-xs font-medium ${style}`}>
                    <Icon name={icon} className="size-3.5" />
                    {text}
                </span>
            </header>

            <div className="border-b border-rule p-5">
                <Stepper
                    items={[
                        {
                            label: 'Allow it',
                            detail: allowed ? 'Your rules allow it' : 'In your rules',
                            state: allowed ? 'done' : 'current',
                        },
                        {
                            label: 'Start a run',
                            detail: 'Choose Claude Code on your computer',
                            state: claude?.reported_at ? 'done' : allowed ? 'current' : 'waiting',
                        },
                        {
                            label: alone ? 'Watch it work' : 'Open it',
                            detail: alone ? 'Or work with it in a terminal' : 'With one command in your terminal',
                            state: claude?.reported_at ? 'done' : 'waiting',
                        },
                    ]}
                />
            </div>

            <div className="grid gap-6 p-5 lg:grid-cols-[3fr_2fr] lg:gap-8">
                <div className="min-w-0">
                    {limits.length === 0 ? (
                        <div className="flex items-start gap-3">
                            <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-tint text-sign">
                                <Icon name="gauge" className="size-5" />
                            </span>
                            <div className="text-sm">
                                <p className="font-medium">
                                    {claude?.reported_at ? 'Your limits have reset' : 'Your limits show here'}
                                </p>
                                <p className="mt-0.5 text-muted">
                                    Claude Code says how much of your 5 hours and your week is used after its first
                                    answer in a run.
                                </p>
                            </div>
                        </div>
                    ) : (
                        <Limits claude={claude!} limits={limits} />
                    )}
                    <div className="mt-5">
                        {allowed ? (
                            <>
                                <Link href="/runs/create" className={primary}>
                                    <Icon name="runs" className="size-3.5" />
                                    Start a run
                                </Link>
                                {terminal && (
                                    <div className="mt-4">
                                        <p className="mb-1.5 text-sm text-muted">
                                            Or start in your terminal. This opens the run that waits for you. If none
                                            does, it asks for the project and the task.
                                        </p>
                                        <CommandBox command={terminal} />
                                    </div>
                                )}
                            </>
                        ) : mine ? (
                            <>
                                <Link
                                    href={`/rule-sets/${mine.own_computer.rule_set}/versions/create#agents`}
                                    className={primary}
                                >
                                    <Icon name="rules" className="size-3.5" />
                                    Allow it in the rules
                                </Link>
                                <p className="mt-2 text-xs text-muted">
                                    Under Agents and models: “Claude Code on people’s own computers”.
                                </p>
                            </>
                        ) : (
                            <p className="text-sm text-muted">
                                A chief engineer can allow it in the rules, under Agents and models.
                            </p>
                        )}
                    </div>
                </div>

                <div className="grid content-start gap-5">
                    <Shares claude={claude} />
                    <ul className="grid gap-2 text-sm text-muted">
                        <li className="flex items-start gap-2">
                            <Icon name="lock" className="mt-0.5 size-4 shrink-0 text-sign" />
                            Your sign-in stays in Claude Code. Tollgate never reads it.
                        </li>
                        <li className="flex items-start gap-2">
                            <Icon name="warning" className="mt-0.5 size-4 shrink-0 text-sign" />
                            It runs outside Tollgate&apos;s sandbox. In a terminal, Claude Code&apos;s own questions
                            protect your computer.{' '}
                            {alone && 'By itself, it can read and change files in its own copy and run nothing.'}
                        </li>
                    </ul>
                </div>
            </div>
        </section>
    );
}

interface Limit {
    key: 'five_hours' | 'week';
    name: string;
    used: number;
    share: number | null;
    resets_at: string | null;
}

/** The limits under way that Claude Code reported, the shorter first. */
function limitsOf(claude: Claude): Limit[] {
    const limits: (Omit<Limit, 'used'> & { used: number | null })[] = [
        {
            key: 'five_hours',
            name: 'These 5 hours',
            used: claude.five_hour_used_percent,
            share: claude.five_hour_limit_percent,
            resets_at: claude.five_hour_resets_at,
        },
        {
            key: 'week',
            name: 'This week',
            used: claude.week_used_percent,
            share: claude.week_limit_percent,
            resets_at: claude.week_resets_at,
        },
    ];
    return limits.flatMap((limit) => (limit.used === null ? [] : [{ ...limit, used: limit.used }]));
}

const clock = (at: string) => {
    const [then, now] = [new Date(at), new Date()];
    const today = then.toDateString() === now.toDateString();
    return then.toLocaleString([], { weekday: today ? undefined : 'long', hour: 'numeric', minute: '2-digit' });
};

/** Both limits as Claude Code reported them, each with a mark where the person wants it to stop. */
function Limits({ claude, limits }: { claude: Claude; limits: Limit[] }) {
    return (
        <>
            <ul className="grid gap-5">
                {limits.map((limit) => (
                    <Gauge key={limit.key} limit={limit} />
                ))}
            </ul>
            {claude.reached && (
                <p className="mt-4 flex items-start gap-2 rounded-lg border border-amber bg-amber/15 px-3 py-2 text-sm">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    {claude.stopped
                        ? 'Runs on your computer stop here until it resets or you raise your limit. What was done is kept.'
                        : 'Nothing is left of this limit. What Claude Code did in your runs is kept, and you can go on once it resets.'}
                </p>
            )}
            <p className="mt-3 text-xs text-muted">
                Everything your plan covers counts, not only Tollgate. Last reported{' '}
                {claude.reported_at &&
                    new Date(claude.reported_at).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })}
                .
            </p>
        </>
    );
}

function Gauge({ limit: { name, used, share, resets_at } }: { limit: Limit }) {
    const full = used >= (share ?? 100);
    const label = `${name}: ${used}% used${share === null ? '' : `, stops at ${share}%`}`;
    return (
        <li>
            <p className="mb-1.5 flex flex-wrap items-baseline justify-between gap-x-3">
                <span className="text-sm font-medium">{name}</span>
                <span>
                    <span className="text-2xl font-semibold tabular-nums">{used}%</span>{' '}
                    <span className="text-sm text-muted">used</span>
                </span>
            </p>
            <div className="relative" role="img" aria-label={label} title={label}>
                <div className="h-2.5 overflow-hidden rounded-full bg-paper">
                    <div
                        className={`h-full rounded-full ${full ? 'bg-amber' : 'bg-sign'}`}
                        style={{ width: `${Math.min(100, Math.max(used, 1.5))}%` }}
                    />
                </div>
                {share !== null && (
                    <span
                        className="absolute -top-1 -bottom-1 w-0.5 -translate-x-1/2 rounded bg-ink"
                        style={{ left: `${share}%` }}
                    />
                )}
            </div>
            <div className="mt-1.5 flex flex-wrap justify-between gap-x-4 gap-y-1 text-xs text-muted">
                <span>{resets_at && <>Resets {clock(resets_at)}</>}</span>
                <span>{share !== null && <>Stops at {share}%</>}</span>
            </div>
        </li>
    );
}

const shares = [
    { label: '50%', value: '50' },
    { label: '80%', value: '80' },
    { label: '95%', value: '95' },
    { label: 'No limit', value: '' },
];

const shareFields = [
    { key: 'five_hour_limit_percent', id: 'share-hours', of: 'each 5 hours' },
    { key: 'week_limit_percent', id: 'share-week', of: 'each week' },
] as const;

/** Where the person wants Claude Code to stop, in each of the plan's limits. */
function Shares({ claude }: { claude: Claude | null }) {
    const text = (percent: number | null | undefined) => (percent == null ? '' : `${percent}`);
    const saved = {
        five_hour_limit_percent: text(claude?.five_hour_limit_percent),
        week_limit_percent: text(claude?.week_limit_percent),
    };
    const form = useForm(saved);
    const save = (next: typeof saved) => {
        form.setData(next);
        form.transform(() => next);
        form.put('/accounts/claude', { preserveScroll: true });
    };
    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                save(form.data);
            }}
        >
            <p className="text-sm font-medium">Stop at this much of</p>
            {shareFields.map(({ key, id, of }) => (
                <div key={key} className="mt-3">
                    <label htmlFor={id} className="mb-1.5 block text-sm text-muted">
                        {of}
                    </label>
                    <div className="flex flex-wrap items-center gap-1.5 text-sm">
                        {shares.map((share) => (
                            <Preset
                                key={share.label}
                                label={share.label}
                                chosen={saved[key] === share.value}
                                disabled={form.processing}
                                onChoose={() => save({ ...saved, [key]: share.value })}
                            />
                        ))}
                        <input
                            id={id}
                            inputMode="numeric"
                            value={form.data[key]}
                            onChange={(event) => form.setData(key, event.target.value)}
                            placeholder="none"
                            className="w-16 rounded-lg border border-rule px-2.5 py-1.5 tabular-nums"
                        />
                        <span className="text-muted">%</span>
                        {form.data[key] !== saved[key] && (
                            <button type="submit" disabled={form.processing} className={secondary}>
                                Save
                            </button>
                        )}
                    </div>
                    {form.errors[key] && <p className="mt-1 text-xs text-stop">{form.errors[key]}</p>}
                </div>
            ))}
            <p className="mt-3 text-xs text-muted">
                Leaves the rest for your own work.{' '}
                <Link href="/notifications" className="text-sign hover:underline">
                    Choose how you hear
                </Link>{' '}
                when a limit is reached or resets.
            </p>
        </form>
    );
}

/** One ready-made limit, saved as soon as it is chosen. */
function Preset({
    label,
    chosen,
    disabled,
    onChoose,
}: {
    label: string;
    chosen: boolean;
    disabled: boolean;
    onChoose: () => void;
}) {
    return (
        <button
            type="button"
            disabled={disabled}
            aria-pressed={chosen}
            onClick={onChoose}
            className={`rounded-full border px-3 py-1 text-xs font-medium ${
                chosen ? 'border-sign bg-sign text-white' : 'border-rule bg-white hover:bg-paper'
            }`}
        >
            {label}
        </button>
    );
}

/** From nothing to a first run: connect, let Codex use the plan, start a run. */
function steps(standing: Standing, routed: boolean) {
    const connected = standing === 'ready' || standing === 'week_used';
    const state = (done: boolean, reached: boolean): StepState => (done ? 'done' : reached ? 'current' : 'waiting');
    return [
        {
            label: 'Connect',
            detail: connected ? 'You are signed in' : 'Sign in at OpenAI',
            state: state(connected, true),
        },
        {
            label: 'Let Codex use it',
            detail: routed ? 'A route uses your plan' : 'Add a route for it',
            state: state(routed, connected),
        },
        {
            label: 'Start a run',
            detail: 'Choose Codex as the agent',
            state: state(false, connected && routed),
        },
    ];
}

function Pill({ standing }: { standing: Standing }) {
    const [text, style, icon] = {
        ready: ['Connected', 'bg-good/60 text-ink', 'connected'] as const,
        week_used: ['Weekly limit reached', 'bg-amber text-ink', 'warning'] as const,
        sign_in_expired: ['Sign in again', 'bg-amber text-ink', 'warning'] as const,
        not_connected: ['Not connected', 'bg-rule/50 text-muted', 'key'] as const,
    }[standing];
    return (
        <span className={`flex items-center gap-1.5 rounded-full px-3 py-1 text-xs font-medium ${style}`}>
            <Icon name={icon} className="size-3.5" />
            {text}
        </span>
    );
}

function Connect({ expired }: { expired: boolean }) {
    return (
        <div className="p-5">
            {expired && (
                <p className="mb-4 flex items-start gap-2 text-sm">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    Your ChatGPT sign-in ended, so runs can&apos;t use your plan. Your limits and routes are kept.
                </p>
            )}
            <Form action="/accounts/chatgpt/sign-in" method="post">
                {({ processing }) => (
                    <button type="submit" disabled={processing} className={primary}>
                        <Icon name="key" className="size-4" />
                        {expired ? 'Sign in to ChatGPT again' : 'Connect ChatGPT'}
                    </button>
                )}
            </Form>
            <ul className="mt-4 grid gap-x-6 gap-y-2 text-sm text-muted sm:grid-cols-3">
                <li className="flex items-start gap-2">
                    <Icon name="lock" className="mt-0.5 size-4 shrink-0 text-sign" />
                    You sign in at OpenAI. Tollgate never sees your password, and the agent never sees your sign-in.
                </li>
                <li className="flex items-start gap-2">
                    <Icon name="gauge" className="mt-0.5 size-4 shrink-0 text-sign" />
                    You set how much Tollgate may use in a week.
                </li>
                <li className="flex items-start gap-2">
                    <Icon name="stop" className="mt-0.5 size-4 shrink-0 text-sign" />
                    Disconnect at any time. The tokens are deleted.
                </li>
            </ul>
            <p className="mt-4 text-sm text-muted">
                OpenAI decides which ChatGPT plans and workspaces other apps may use. If yours isn&apos;t one, its page
                says that a permission is unavailable.
            </p>
        </div>
    );
}

/** OpenAI only sends people back to their own computer, so elsewhere they bring the answer over. */
function FinishSignIn({ signIn }: { signIn: { url: string; returns_here: boolean } }) {
    const form = useForm({ address: '' });
    const cancel = (
        <button
            type="button"
            onClick={() => router.delete('/accounts/chatgpt/sign-in')}
            className="text-sm text-muted underline-offset-2 hover:underline"
        >
            Cancel
        </button>
    );
    if (signIn.returns_here) {
        return (
            <div className="flex flex-wrap items-center gap-4 p-5">
                <p className="w-full text-sm">
                    A sign-in is under way. Finish it at OpenAI and you come straight back here.
                </p>
                <a href={signIn.url} className={primary}>
                    <Icon name="arrow" className="size-4" />
                    Continue at ChatGPT
                </a>
                {cancel}
            </div>
        );
    }
    return (
        <ol className="grid gap-5 p-5 text-sm">
            <li className="grid grid-cols-[1.75rem_1fr] gap-3">
                <Number value={1} />
                <div>
                    <p className="mb-2 font-medium">Sign in at ChatGPT and allow Tollgate</p>
                    <a href={signIn.url} target="_blank" rel="noreferrer" className={primary}>
                        <Icon name="arrow" className="size-4" />
                        Open ChatGPT in a new tab
                    </a>
                </div>
            </li>
            <li className="grid grid-cols-[1.75rem_1fr] gap-3">
                <Number value={2} />
                <div>
                    <p className="font-medium">Copy the address of the page that won&apos;t load</p>
                    <p className="mt-1 text-muted">
                        OpenAI sends you to a page on your own computer, and this Tollgate runs somewhere else, so your
                        browser says it can&apos;t connect. That is expected. The address starts with{' '}
                        <code className="font-mono text-xs break-all text-ink">
                            http://127.0.0.1:1455/auth/callback
                        </code>
                        .
                    </p>
                </div>
            </li>
            <li className="grid grid-cols-[1.75rem_1fr] gap-3">
                <Number value={3} />
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        form.put('/accounts/chatgpt/sign-in');
                    }}
                >
                    <label htmlFor="address" className="mb-2 block font-medium">
                        Paste it here
                    </label>
                    <div className="flex flex-wrap items-center gap-3">
                        <input
                            id="address"
                            value={form.data.address}
                            onChange={(event) => form.setData('address', event.target.value)}
                            placeholder="http://127.0.0.1:1455/auth/callback?…"
                            autoComplete="off"
                            className="min-w-0 flex-1 basis-64 rounded-lg border border-rule px-3 py-2 font-mono text-xs"
                        />
                        <button type="submit" disabled={form.processing || !form.data.address} className={primary}>
                            Finish
                        </button>
                        {cancel}
                    </div>
                    {form.errors.address && <p className="mt-1 text-xs text-stop">{form.errors.address}</p>}
                </form>
            </li>
        </ol>
    );
}

function Number({ value }: { value: number }) {
    return (
        <span
            className="flex size-7 items-center justify-center rounded-full bg-tint text-sm font-semibold text-sign"
            aria-hidden="true"
        >
            {value}
        </span>
    );
}

/** What the week has used, day by day, against the limit the person set. */
function Usage({ account, days }: { account: ChatGpt; days: Day[] }) {
    const limit = account.weekly_token_limit;
    const used = account.week_used;
    const left = limit === null ? null : Math.max(0, limit - used);
    return (
        <div className="grid gap-6 p-5 lg:grid-cols-[3fr_2fr] lg:gap-8">
            <div className="min-w-0">
                {account.notice && (
                    <p className="mb-4 flex items-start gap-2 rounded-lg border border-amber bg-amber/15 px-3 py-2 text-sm">
                        <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                        {account.notice}
                    </p>
                )}
                <div className="mb-2 flex flex-wrap items-baseline justify-between gap-x-4">
                    <p>
                        <span className="text-3xl font-semibold tabular-nums">{tokens(used)}</span>{' '}
                        <span className="text-sm text-muted">
                            {limit === null
                                ? 'tokens in the last 7 days'
                                : `of ${tokens(limit)} tokens in the last 7 days`}
                        </span>
                    </p>
                    {limit !== null && limit > 0 && (
                        <span className="text-sm font-medium tabular-nums">
                            {Math.min(100, Math.round((used / limit) * 100))}%
                        </span>
                    )}
                </div>
                {limit !== null && (
                    <UsageBar
                        used={used}
                        limit={limit}
                        label={`${tokens(used)} of ${tokens(limit)} tokens used, ${tokens(left ?? 0)} left`}
                    />
                )}
                {left === 0 && (
                    <p className="mt-2 text-sm">
                        Your runs use other routes, or wait, until older use passes out of the 7 days or you raise the
                        limit.
                    </p>
                )}
                <DayBars days={days} />
            </div>

            <div className="grid content-start gap-5">
                <WeeklyLimit limit={limit} />
                <div className="text-sm">
                    <p className="font-medium">OpenAI&apos;s side</p>
                    <p className="mt-1 text-muted">
                        Your plan has its own limits, which Tollgate can&apos;t see. You can also cap Tollgate&apos;s
                        share of them in{' '}
                        <a
                            href="https://chatgpt.com/settings/usage"
                            target="_blank"
                            rel="noreferrer"
                            className="text-sign underline underline-offset-2"
                        >
                            ChatGPT&apos;s usage settings
                        </a>
                        .
                    </p>
                </div>
                <Disconnect />
            </div>
        </div>
    );
}

/** One bar for each of the last seven days, with its tokens on hover, focus or tap. */
function DayBars({ days }: { days: Day[] }) {
    const [shown, setShown] = useState<number | null>(null);
    const most = Math.max(...days.map((day) => day.tokens), 1);
    const name = (day: string, length: 'short' | 'long') =>
        new Date(`${day}T12:00:00`).toLocaleDateString(undefined, { weekday: length });
    const picked = shown === null ? null : days[shown];
    return (
        <div className="mt-5">
            <p className="mb-2 h-4 text-xs text-muted" aria-live="polite">
                {picked ? (
                    <>
                        {name(picked.day, 'long')}:{' '}
                        <span className="font-medium text-ink">{tokens(picked.tokens)} tokens</span>
                    </>
                ) : (
                    'Tokens each day'
                )}
            </p>
            <ul className="flex h-24 items-end gap-1.5" onMouseLeave={() => setShown(null)}>
                {days.map((day, index) => (
                    <li key={day.day} className="flex h-full flex-1">
                        <button
                            type="button"
                            onMouseEnter={() => setShown(index)}
                            onFocus={() => setShown(index)}
                            onBlur={() => setShown(null)}
                            onClick={() => setShown(index)}
                            aria-label={`${name(day.day, 'long')}: ${tokens(day.tokens)} tokens`}
                            className="flex h-full w-full flex-col items-center justify-end gap-1 rounded"
                        >
                            <span
                                className={`w-full max-w-10 rounded-t ${
                                    day.tokens === 0 ? 'bg-rule' : shown === index ? 'bg-sign-deep' : 'bg-sign'
                                }`}
                                style={{
                                    height: day.tokens === 0 ? '2px' : `${Math.max((day.tokens / most) * 76, 4)}%`,
                                }}
                            />
                            <span className="text-xs text-muted">{name(day.day, 'short')}</span>
                        </button>
                    </li>
                ))}
            </ul>
        </div>
    );
}

const presets = [
    { label: '1M', value: '1' },
    { label: '5M', value: '5' },
    { label: '20M', value: '20' },
    { label: 'No limit', value: '' },
];

function WeeklyLimit({ limit }: { limit: number | null }) {
    const saved = limit === null ? '' : `${limit / 1_000_000}`;
    const form = useForm({ weekly_millions: saved });
    const save = (value: string) => {
        form.setData('weekly_millions', value);
        form.transform(() => ({ weekly_millions: value }));
        form.put('/accounts/chatgpt', { preserveScroll: true });
    };
    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                save(form.data.weekly_millions);
            }}
        >
            <label htmlFor="weekly" className="mb-2 block text-sm font-medium">
                Your weekly limit
            </label>
            <div className="mb-2 flex flex-wrap gap-1.5">
                {presets.map((preset) => (
                    <Preset
                        key={preset.label}
                        label={preset.label}
                        chosen={saved === preset.value}
                        disabled={form.processing}
                        onChoose={() => save(preset.value)}
                    />
                ))}
            </div>
            <div className="flex items-center gap-2 text-sm">
                <input
                    id="weekly"
                    inputMode="decimal"
                    value={form.data.weekly_millions}
                    onChange={(event) => form.setData('weekly_millions', event.target.value)}
                    placeholder="none"
                    className="w-20 rounded-lg border border-rule px-3 py-1.5 tabular-nums"
                />
                <span className="text-muted">million tokens</span>
                {form.data.weekly_millions !== saved && (
                    <button type="submit" disabled={form.processing} className={secondary}>
                        Save
                    </button>
                )}
            </div>
            {form.errors.weekly_millions && <p className="mt-1 text-xs text-stop">{form.errors.weekly_millions}</p>}
            <p className="mt-2 text-xs text-muted">Past it, the gateway stops your runs until the use is a week old.</p>
        </form>
    );
}

function Disconnect() {
    const [asking, setAsking] = useState(false);
    const [busy, setBusy] = useState(false);
    if (!asking) {
        return (
            <div className="flex flex-wrap gap-2">
                <button type="button" onClick={() => setAsking(true)} className={`${secondary} text-stop`}>
                    Disconnect
                </button>
                <button
                    type="button"
                    disabled={busy}
                    onClick={() =>
                        router.post(
                            '/accounts/chatgpt/sign-in',
                            { another: true },
                            { onStart: () => setBusy(true), onFinish: () => setBusy(false) },
                        )
                    }
                    className={secondary}
                >
                    Use another account
                </button>
            </div>
        );
    }
    return (
        <div className="rounded-lg border border-rule bg-paper p-3 text-sm">
            <p>Your runs stop using your plan at once, and Tollgate deletes its tokens.</p>
            <div className="mt-2 flex gap-2">
                <button
                    type="button"
                    disabled={busy}
                    onClick={() =>
                        router.delete('/accounts/chatgpt', {
                            onStart: () => setBusy(true),
                            onFinish: () => setBusy(false),
                        })
                    }
                    className="rounded-lg bg-stop px-3 py-1.5 font-medium text-white disabled:opacity-60"
                >
                    Disconnect ChatGPT
                </button>
                <button type="button" onClick={() => setAsking(false)} className={secondary}>
                    Keep it
                </button>
            </div>
        </div>
    );
}

/** One step for the person who also sets the rules: a route their own plan pays for. */
function AddRoute({ place, models, named }: { place: Place; models: Props['models']; named: boolean }) {
    const form = useForm({
        organization_id: place.id,
        name: 'chatgpt-plan',
        provider: 'openai',
        credential: OWN_PLAN,
        model: models[0]?.slug ?? '',
        max_data_class: 'internal',
        run_millions: '5',
    });
    const field = 'w-full rounded-lg border border-rule bg-white px-3 py-2';
    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                form.post('/routes', { preserveScroll: true });
            }}
            className="rounded-xl border border-rule bg-white p-5 text-sm shadow-sm"
        >
            <p className="mb-4">
                {named && <strong>{place.name}: </strong>}
                Codex runs then use the plan of whoever starts them. Your rules still decide what they may touch.
            </p>
            <div className="grid gap-4 sm:grid-cols-3">
                <label className="block">
                    <span className="mb-1 block text-xs text-muted">Model</span>
                    {models.length > 0 ? (
                        <select
                            value={form.data.model}
                            onChange={(event) => form.setData('model', event.target.value)}
                            className={field}
                        >
                            {models.map((model) => (
                                <option key={model.slug} value={model.slug}>
                                    {model.name}
                                </option>
                            ))}
                        </select>
                    ) : (
                        <input
                            value={form.data.model}
                            onChange={(event) => form.setData('model', event.target.value)}
                            placeholder="As Codex names it"
                            className={field}
                        />
                    )}
                    {form.errors.model && <span className="mt-1 block text-xs text-stop">{form.errors.model}</span>}
                </label>
                <label className="block">
                    <span className="mb-1 block text-xs text-muted">Most sensitive code it may see</span>
                    <select
                        value={form.data.max_data_class}
                        onChange={(event) => form.setData('max_data_class', event.target.value)}
                        className={field}
                    >
                        {['public', 'internal', 'confidential', 'restricted'].map((name) => (
                            <option key={name}>{name}</option>
                        ))}
                    </select>
                </label>
                <label className="block">
                    <span className="mb-1 block text-xs text-muted">Most tokens for one run, in millions</span>
                    <input
                        inputMode="decimal"
                        value={form.data.run_millions}
                        onChange={(event) => form.setData('run_millions', event.target.value)}
                        className={field}
                    />
                    {form.errors.run_millions && (
                        <span className="mt-1 block text-xs text-stop">{form.errors.run_millions}</span>
                    )}
                </label>
            </div>
            <button type="submit" disabled={form.processing || !form.data.model} className={`${primary} mt-4`}>
                <Icon name="plus" className="size-4" />
                Let Codex use my plan
            </button>
        </form>
    );
}
