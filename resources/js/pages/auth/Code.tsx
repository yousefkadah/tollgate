import { Form, Link } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import Entrance, { TextField, card, primary } from '../../components/auth/Entrance';
import { Icon, type IconName } from '../../components/icons';

const stops: { icon: IconName; label: string; note: string }[] = [
    { icon: 'check', label: 'Your password', note: 'That was right.' },
    { icon: 'lock', label: 'A code from your app', note: 'Something you have, besides something you know.' },
    { icon: 'dashboard', label: 'You are in', note: 'With everything your role may do.' },
];

export default function Code() {
    return (
        <Entrance
            title="Your code"
            aside={
                <>
                    <h2 className="max-w-md text-4xl leading-tight font-semibold">One more step</h2>
                    <ol className="mt-8 space-y-6">
                        {stops.map((stop, index) => (
                            <li key={stop.label} className="relative flex items-start gap-4">
                                {index < stops.length - 1 && (
                                    <span
                                        aria-hidden="true"
                                        className="absolute top-10 -bottom-6 left-5 w-0.5 -translate-x-1/2 bg-white/25"
                                    />
                                )}
                                <span
                                    className={`flex size-10 shrink-0 items-center justify-center rounded-full ${
                                        index === 1 ? 'bg-amber text-ink' : 'bg-white/15'
                                    }`}
                                >
                                    <Icon name={stop.icon} className="size-5" />
                                </span>
                                <span>
                                    <span className="block font-medium">{stop.label}</span>
                                    <span className="block text-sm text-white/75">{stop.note}</span>
                                </span>
                            </li>
                        ))}
                    </ol>
                </>
            }
        >
            <Form action="/login/code" method="post" resetOnError={['code']} className={card}>
                {({ errors, processing }) => (
                    <div className="space-y-4">
                        <div className="flex items-start justify-between gap-4">
                            <div>
                                <h1 className="text-xl font-semibold">Your code</h1>
                                <p className="mt-1 text-sm text-muted">
                                    Open your authenticator app and type the six digits it shows for Tollgate.
                                </p>
                            </div>
                            <Countdown />
                        </div>
                        <TextField
                            name="code"
                            label="Code"
                            autoFocus
                            autoComplete="one-time-code"
                            autoCapitalize="none"
                            spellCheck={false}
                            maxLength={32}
                            placeholder="123 456"
                            error={errors.code}
                        />
                        <button type="submit" disabled={processing} className={primary}>
                            Go on
                        </button>
                        <p className="text-xs text-muted">
                            Without your phone, type one of the codes you put away. Each of those works once. With none
                            left, whoever runs Tollgate can let you in again.
                        </p>
                    </div>
                )}
            </Form>
            <p className="mt-4 text-center text-sm">
                <Link href="/login" className="text-sign hover:underline">
                    Log in as someone else
                </Link>
            </p>
        </Entrance>
    );
}

/** How long the code the app shows now still counts: it makes a new one every 30 seconds. */
function Countdown() {
    const [left, setLeft] = useState<number | null>(null);
    useEffect(() => {
        const look = () => setLeft(30 - (Math.floor(Date.now() / 1000) % 30));
        look();
        const timer = setInterval(look, 1000);
        return () => clearInterval(timer);
    }, []);
    const round = 2 * Math.PI * 18;
    return (
        <span
            className="relative flex size-12 shrink-0 items-center justify-center"
            title="Until the app shows a new code"
        >
            <svg viewBox="0 0 44 44" aria-hidden="true" className="absolute inset-0 size-full -rotate-90">
                <circle cx="22" cy="22" r="18" fill="none" strokeWidth="4" className="stroke-rule" />
                <circle
                    cx="22"
                    cy="22"
                    r="18"
                    fill="none"
                    strokeWidth="4"
                    strokeLinecap="round"
                    strokeDasharray={round}
                    strokeDashoffset={round * (1 - (left ?? 30) / 30)}
                    className={left !== null && left <= 5 ? 'stroke-amber' : 'stroke-sign'}
                />
            </svg>
            <span className="text-xs font-medium tabular-nums">{left ?? ''}</span>
        </span>
    );
}
