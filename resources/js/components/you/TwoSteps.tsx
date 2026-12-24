import { Form } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import { TextField } from '../auth/Entrance';
import { copyText } from '../copy';
import { Icon } from '../icons';
import { qr, qrPath } from './qr';

/** The app to pair, between asking for a key and proving that the app has it. */
export interface Pairing {
    key: string;
    /** What the picture says. */
    address: string;
}

export interface On {
    since: string;
    /** How many of the codes to put away are left. */
    spare: number;
}

const button =
    'flex min-h-10 items-center gap-2 rounded-lg px-4 text-sm font-medium disabled:opacity-60 bg-sign text-white shadow-sm hover:bg-sign-deep';

/** A code from an app after the password: off, being paired, or on. */
export default function TwoSteps({
    pairing,
    on,
    spareCodes,
}: {
    pairing: Pairing | null;
    on: On | null;
    /** Shown on the one page after they were made. */
    spareCodes: string[] | null;
}) {
    return (
        <>
            {spareCodes && <PutAway codes={spareCodes} />}
            {on ? <IsOn on={on} /> : pairing ? <Pair pairing={pairing} /> : <IsOff />}
        </>
    );
}

function IsOff() {
    const [asked, setAsked] = useState(false);
    return (
        <>
            <p className="mb-4 text-sm text-muted">
                With a second step, somebody who learns your password still can&apos;t approve anything as you. An
                authenticator app on your phone makes the codes.
            </p>
            {asked ? (
                <Form
                    action="/you/second-step"
                    method="post"
                    options={{ preserveScroll: true }}
                    className="max-w-sm space-y-3"
                >
                    {({ errors, processing }) => (
                        <>
                            <TextField
                                name="current_password"
                                id="step_password"
                                label="Your password, to be sure it is you"
                                type="password"
                                autoComplete="current-password"
                                autoFocus
                                error={errors.current_password}
                            />
                            <button type="submit" disabled={processing} className={button}>
                                Go on
                                <Icon name="arrow" />
                            </button>
                        </>
                    )}
                </Form>
            ) : (
                <button type="button" onClick={() => setAsked(true)} className={button}>
                    <Icon name="lock" />
                    Add a second step
                </button>
            )}
        </>
    );
}

function Pair({ pairing }: { pairing: Pairing }) {
    const code = useMemo(() => qr(pairing.address), [pairing.address]);
    const [copied, setCopied] = useState<boolean | null>(null);
    const side = code.length + 8;
    return (
        <div className="grid gap-6 sm:grid-cols-[auto_1fr]">
            <svg
                viewBox={`-4 -4 ${side} ${side}`}
                role="img"
                aria-label="The code to scan with your authenticator app"
                shapeRendering="crispEdges"
                className="size-52 rounded-xl border border-rule bg-white"
            >
                <path d={qrPath(code)} fill="#000" />
            </svg>
            <ol className="space-y-4 text-sm">
                <li>
                    <p className="font-medium">1. Scan this with your authenticator app</p>
                    <p className="text-muted">
                        Any app that makes six-digit codes works, such as the one your phone keeps passwords in.
                    </p>
                    <details className="mt-1">
                        <summary className="cursor-pointer text-sign">I can&apos;t scan it</summary>
                        <p className="mt-2 mb-1 text-muted">Type this key in the app instead:</p>
                        <p className="flex flex-wrap items-center gap-2">
                            <code className="rounded bg-paper px-2 py-1 font-mono break-all">
                                {pairing.key.match(/.{1,4}/g)?.join(' ')}
                            </code>
                            <button
                                type="button"
                                onClick={async () => setCopied(await copyText(pairing.key))}
                                className="flex items-center gap-1 text-sign hover:underline"
                            >
                                <Icon name={copied ? 'check' : 'copy'} className="size-3.5" />
                                {copied ? 'Copied' : copied === false ? 'Select it to copy' : 'Copy'}
                            </button>
                        </p>
                    </details>
                </li>
                <li>
                    <p className="mb-2 font-medium">2. Type the code it shows</p>
                    <Form
                        action="/you/second-step"
                        method="put"
                        options={{ preserveScroll: true }}
                        className="flex max-w-xs items-start gap-2"
                    >
                        {({ errors, processing }) => (
                            <>
                                <div className="min-w-0 flex-1">
                                    <input
                                        name="code"
                                        required
                                        inputMode="numeric"
                                        autoComplete="one-time-code"
                                        aria-label="The code your app shows"
                                        placeholder="123 456"
                                        className="w-full rounded-lg border border-rule px-3 py-2 tabular-nums focus:border-sign"
                                    />
                                    {errors.code && <p className="mt-1 text-sm text-stop">{errors.code}</p>}
                                </div>
                                <button type="submit" disabled={processing} className={button}>
                                    Turn it on
                                </button>
                            </>
                        )}
                    </Form>
                </li>
            </ol>
        </div>
    );
}

function IsOn({ on }: { on: On }) {
    const [asked, setAsked] = useState(false);
    return (
        <>
            <p className="flex items-center gap-2 text-sm">
                <span className="flex size-7 shrink-0 items-center justify-center rounded-full bg-good text-sign">
                    <Icon name="check" />
                </span>
                <span>
                    On since {new Date(on.since).toLocaleDateString([], { dateStyle: 'medium' })}.{' '}
                    <span className={on.spare < 3 ? 'font-medium text-ink' : 'text-muted'}>
                        {on.spare === 0
                            ? 'None of the codes you put away is left. Turn it off and on for new ones.'
                            : `${on.spare} of the codes you put away ${on.spare === 1 ? 'is' : 'are'} left.`}
                    </span>
                </span>
            </p>
            {asked ? (
                <Form
                    action="/you/second-step"
                    method="delete"
                    options={{ preserveScroll: true }}
                    className="mt-4 max-w-sm space-y-3"
                >
                    {({ errors, processing }) => (
                        <>
                            <TextField
                                name="current_password"
                                id="step_password"
                                label="Your password, to be sure it is you"
                                type="password"
                                autoComplete="current-password"
                                autoFocus
                                error={errors.current_password}
                            />
                            <button
                                type="submit"
                                disabled={processing}
                                className="min-h-10 rounded-lg bg-stop px-4 text-sm font-medium text-white hover:opacity-90 disabled:opacity-60"
                            >
                                Let my password alone open it
                            </button>
                        </>
                    )}
                </Form>
            ) : (
                <button type="button" onClick={() => setAsked(true)} className="mt-3 text-sm text-stop hover:underline">
                    Turn it off
                </button>
            )}
        </>
    );
}

function PutAway({ codes }: { codes: string[] }) {
    const [copied, setCopied] = useState<boolean | null>(null);
    return (
        <div className="mb-5 rounded-xl border-2 border-amber p-4">
            <p className="font-medium">Put these codes away</p>
            <p className="mb-3 text-sm text-muted">
                Without your phone, each of them lets you in once. They are shown only now.
            </p>
            <ul className="grid grid-cols-2 gap-x-6 gap-y-1 font-mono text-sm sm:grid-cols-4">
                {codes.map((code) => (
                    <li key={code}>{code}</li>
                ))}
            </ul>
            <button
                type="button"
                onClick={async () => setCopied(await copyText(codes.join('\n')))}
                className="mt-3 flex min-h-9 items-center gap-1.5 rounded-lg border border-rule px-3.5 text-sm font-medium hover:border-sign hover:text-sign"
            >
                <Icon name={copied ? 'check' : 'copy'} />
                {copied ? 'Copied' : copied === false ? 'Select them to copy' : 'Copy them'}
            </button>
        </div>
    );
}
