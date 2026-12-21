import { Form, Link, router, useForm } from '@inertiajs/react';
import { useState } from 'react';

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

interface Place {
    id: number;
    name: string;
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
    sign_in: { url: string; returns_here: boolean } | null;
    days: Day[];
    models: { slug: string; name: string }[];
    organizations: Place[];
}

const primary =
    'inline-flex items-center gap-2 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60';
const secondary =
    'inline-flex items-center gap-2 rounded-lg border border-rule bg-white px-3 py-1.5 text-sm hover:bg-paper disabled:opacity-60';

export default function Index({ chatgpt, sign_in, days, models, organizations }: Props) {
    const standing = chatgpt?.standing ?? 'not_connected';
    const connected = standing === 'ready' || standing === 'week_used';
    const routed = organizations.filter((place) => place.routes.length > 0);
    const canRoute = organizations.filter((place) => place.can_add && place.routes.length === 0);

    return (
        <Layout title="Your accounts">
            <h1 className="mb-2 text-2xl font-semibold">Your accounts</h1>
            <p className="mb-6 max-w-3xl text-sm text-muted">
                Use a plan you already pay for instead of an API key. Only runs you start use it, and the agent never
                sees your sign-in: Tollgate adds it to each request after the request has passed the gateway&apos;s
                checks.
            </p>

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
                    You sign in at OpenAI. Tollgate never sees your password.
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
                    <button
                        key={preset.label}
                        type="button"
                        disabled={form.processing}
                        aria-pressed={saved === preset.value}
                        onClick={() => save(preset.value)}
                        className={`rounded-full border px-3 py-1 text-xs font-medium ${
                            saved === preset.value
                                ? 'border-sign bg-sign text-white'
                                : 'border-rule bg-white hover:bg-paper'
                        }`}
                    >
                        {preset.label}
                    </button>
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
