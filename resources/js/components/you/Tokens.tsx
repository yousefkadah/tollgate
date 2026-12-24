import { Form, router } from '@inertiajs/react';
import { useState } from 'react';

import CommandBox from '../CommandBox';
import { TextField } from '../auth/Entrance';
import { Icon } from '../icons';
import { ago } from '../progress';

export interface Token {
    id: number;
    name: string;
    scopes: ('runs:submit' | 'runs:read')[];
    last_used_at: string | null;
    expires_at: string | null;
    created_at: string;
}

export interface NewToken {
    id: number;
    name: string;
    token: string;
    until: string;
}

const day = (at: string) => new Date(at).toLocaleDateString([], { dateStyle: 'medium' });

/** What scripts and CI use to start or read runs as this person, each until its end. */
export default function Tokens({
    tokens,
    made,
    startsRuns,
    usualDays,
    longestDays,
}: {
    tokens: { token: Token; works: boolean }[];
    made: NewToken | null;
    startsRuns: boolean;
    usualDays: number;
    longestDays: number;
}) {
    const [making, setMaking] = useState(false);
    const [days, setDays] = useState(usualDays);
    const lengths = [30, usualDays, 180, longestDays].filter((one, at, all) => all.indexOf(one) === at);
    return (
        <>
            <p className="mb-4 text-sm text-muted">
                For scripts and CI. A token starts runs or reads them, as you. It never approves a change, edits a rule
                or reads a key: those need you, logged in.
            </p>
            {made && (
                <div className="mb-4 rounded-xl border-2 border-amber p-4">
                    <p className="font-medium">Copy {made.name} now</p>
                    <p className="mb-3 text-sm text-muted">
                        It is shown only this once, and works until {day(made.until)}.
                    </p>
                    <CommandBox command={made.token} />
                </div>
            )}
            {tokens.length > 0 && (
                <ul className="mb-4 divide-y divide-rule rounded-xl border border-rule">
                    {tokens.map(({ token, works }) => (
                        <Row key={token.id} token={token} works={works} />
                    ))}
                </ul>
            )}
            {making ? (
                <Form
                    action="/api-tokens"
                    method="post"
                    options={{ preserveScroll: true }}
                    onSuccess={() => setMaking(false)}
                    className="max-w-md space-y-4 rounded-xl border border-rule p-4"
                >
                    {({ errors, processing }) => (
                        <>
                            <TextField
                                name="name"
                                id="token_name"
                                label="What it is for"
                                placeholder="Nightly build"
                                maxLength={100}
                                autoFocus
                                error={errors.name}
                            />
                            <fieldset>
                                <legend className="mb-1.5 text-sm font-medium">How long it works</legend>
                                <div className="flex flex-wrap gap-2">
                                    {lengths.map((length) => (
                                        <label
                                            key={length}
                                            className={`cursor-pointer rounded-lg border px-3 py-1.5 text-sm has-focus-visible:outline-3 has-focus-visible:outline-amber ${
                                                days === length
                                                    ? 'border-sign bg-tint font-medium text-sign'
                                                    : 'border-rule hover:border-sign'
                                            }`}
                                        >
                                            <input
                                                type="radio"
                                                name="days"
                                                value={length}
                                                checked={days === length}
                                                onChange={() => setDays(length)}
                                                className="sr-only"
                                            />
                                            {length === 365 ? 'A year' : `${length} days`}
                                        </label>
                                    ))}
                                </div>
                                {errors.days && <p className="mt-1 text-sm text-stop">{errors.days}</p>}
                            </fieldset>
                            {startsRuns && (
                                <label className="flex items-start gap-2 text-sm">
                                    <input
                                        type="checkbox"
                                        name="starts_runs"
                                        value="1"
                                        defaultChecked
                                        className="mt-0.5 size-4 accent-sign"
                                    />
                                    <span>
                                        It starts runs too
                                        <span className="block text-muted">Without this, it only reads them.</span>
                                    </span>
                                </label>
                            )}
                            <div className="flex gap-2">
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 text-sm font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                                >
                                    <Icon name="key" />
                                    Make it
                                </button>
                                <button
                                    type="button"
                                    onClick={() => setMaking(false)}
                                    className="min-h-10 rounded-lg px-4 text-sm text-muted hover:bg-paper hover:text-ink"
                                >
                                    Cancel
                                </button>
                            </div>
                        </>
                    )}
                </Form>
            ) : (
                <button
                    type="button"
                    onClick={() => setMaking(true)}
                    className="flex min-h-10 items-center gap-2 rounded-lg border border-rule px-4 text-sm font-medium hover:border-sign hover:text-sign"
                >
                    <Icon name="plus" />
                    New token
                </button>
            )}
        </>
    );
}

function Row({ token, works }: { token: Token; works: boolean }) {
    const [sure, setSure] = useState(false);
    return (
        <li className="flex flex-wrap items-center gap-x-3 gap-y-2 px-4 py-3 text-sm">
            <Icon name="key" className={`size-4 shrink-0 ${works ? 'text-sign' : 'text-muted'}`} />
            <div className="min-w-0 flex-1 basis-48">
                <p className="truncate font-medium">{token.name}</p>
                <p className="text-xs text-muted">
                    {token.scopes.includes('runs:submit') ? 'Starts and reads runs' : 'Reads runs'} ·{' '}
                    {token.last_used_at ? `used ${ago(token.last_used_at)}` : 'never used'}
                </p>
                {works && token.expires_at && <Left from={token.created_at} until={token.expires_at} />}
            </div>
            <span className={`text-xs ${works ? 'text-muted' : 'font-medium text-stop'}`}>
                {!works ? "Doesn't work anymore" : token.expires_at ? `Until ${day(token.expires_at)}` : ''}
            </span>
            {sure ? (
                <span className="flex gap-2">
                    <button
                        type="button"
                        onClick={() => router.delete(`/api-tokens/${token.id}`, { preserveScroll: true })}
                        className="min-h-8 rounded-lg bg-stop px-3 text-xs font-medium text-white"
                    >
                        Stop it now
                    </button>
                    <button type="button" onClick={() => setSure(false)} className="text-xs text-muted">
                        Keep
                    </button>
                </span>
            ) : (
                <button type="button" onClick={() => setSure(true)} className="text-xs text-stop hover:underline">
                    Cancel it
                </button>
            )}
        </li>
    );
}

/** How much of a token's time is left, as a bar that runs down. */
function Left({ from, until }: { from: string; until: string }) {
    const [start, end] = [new Date(from).getTime(), new Date(until).getTime()];
    const share = Math.min(1, Math.max(0, (end - Date.now()) / Math.max(1, end - start)));
    return (
        <span aria-hidden="true" className="mt-1.5 block h-1 max-w-48 overflow-hidden rounded-full bg-rule/60">
            <span
                className={`block h-full rounded-full ${share < 0.15 ? 'bg-amber' : 'bg-sign'}`}
                style={{ width: `${share * 100}%` }}
            />
        </span>
    );
}
