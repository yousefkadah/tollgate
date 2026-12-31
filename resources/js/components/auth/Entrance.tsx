import { Head, usePage } from '@inertiajs/react';
import { type InputHTMLAttributes, type ReactNode, useEffect, useRef, useState } from 'react';

import type { SharedProps } from '../../types';
import { Icon } from '../icons';

function Mark({ back }: { back: string }) {
    return (
        <svg viewBox="0 0 32 32" aria-hidden="true" className="size-8">
            <rect width="32" height="32" rx="7" fill={back} />
            <rect x="5" y="20" width="4" height="8" fill="#fff" />
            <rect x="7" y="15" width="22" height="5" rx="1" fill="#F2B705" />
        </svg>
    );
}

/** The two halves of every page someone sees before they are in: what it is about, and what to do. */
export default function Entrance({ title, aside, children }: { title: string; aside: ReactNode; children: ReactNode }) {
    const { status, problem } = usePage<SharedProps>().props;
    return (
        <>
            <Head title={title} />
            <div className="grid min-h-screen bg-paper font-sans text-ink lg:grid-cols-2">
                <aside className="hidden flex-col justify-between bg-sign p-12 text-white lg:flex">
                    <p className="flex items-center gap-2.5 text-lg font-semibold">
                        <Mark back="#091540" />
                        Tollgate
                    </p>
                    <div>{aside}</div>
                    <p className="text-sm text-white/70">Open source, under the Apache License 2.0.</p>
                </aside>
                <main className="flex items-center justify-center px-6 py-12">
                    <div className="w-full max-w-md">
                        <p className="mb-6 flex items-center gap-2 text-lg font-semibold text-sign lg:hidden">
                            <Mark back="#1B2CC1" />
                            Tollgate
                        </p>
                        {status && (
                            <p role="status" className="mb-4 rounded-lg border border-rule bg-white px-4 py-3 text-sm">
                                {status}
                            </p>
                        )}
                        {problem && (
                            <p
                                role="alert"
                                className="mb-4 rounded-lg border border-stop/40 bg-white px-4 py-3 text-sm"
                            >
                                {problem}
                            </p>
                        )}
                        {children}
                    </div>
                </main>
            </div>
        </>
    );
}

export const card = 'rounded-xl border border-rule bg-white p-6 shadow-sm';

export const primary =
    'flex w-full items-center justify-center gap-2 rounded-lg bg-sign px-4 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60';

const box = 'w-full scroll-my-24 rounded-lg border border-rule py-2 focus:border-sign';

/** A password, with an eye that shows what was typed until it is pressed again or sent. */
function Password({ id, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
    const input = useRef<HTMLInputElement>(null);
    const [shown, setShown] = useState(false);
    useEffect(() => {
        const form = input.current?.form;
        const hide = () => setShown(false);
        form?.addEventListener('submit', hide);
        return () => form?.removeEventListener('submit', hide);
    }, []);
    return (
        <div className="relative">
            <input
                ref={input}
                id={id}
                className={`${box} pr-11 pl-3 [&::-ms-reveal]:hidden`}
                {...rest}
                type={shown ? 'text' : 'password'}
                // Some browsers send a text away to look for mistakes in it.
                spellCheck={false}
                autoCapitalize="none"
                autoCorrect="off"
            />
            <button
                type="button"
                aria-label={shown ? 'Hide password' : 'Show password'}
                aria-controls={id}
                onClick={() => setShown(!shown)}
                className="absolute inset-y-0 right-0 grid w-11 place-items-center rounded-r-lg text-muted hover:text-sign"
            >
                <Icon name={shown ? 'eyeOff' : 'eye'} className="size-5" />
            </button>
        </div>
    );
}

export function TextField({
    name,
    label,
    error,
    id = name,
    ...rest
}: {
    name: string;
    label: string;
    error?: string;
} & InputHTMLAttributes<HTMLInputElement>) {
    const input = {
        id,
        name,
        required: true,
        'aria-invalid': error ? true : undefined,
        'aria-describedby': error ? `${id}-error` : undefined,
        ...rest,
    };
    return (
        <div>
            <label htmlFor={id} className="mb-1 block text-sm font-medium">
                {label}
            </label>
            {rest.type === 'password' ? <Password {...input} /> : <input className={`${box} px-3`} {...input} />}
            {error && (
                <p id={`${id}-error`} className="mt-1 text-sm text-stop">
                    {error}
                </p>
            )}
        </div>
    );
}

/** A new password, typed twice. */
export function NewPassword({ error, label = 'Password' }: { error?: string; label?: string }) {
    return (
        <div className="grid items-start gap-4 sm:grid-cols-2">
            <TextField
                name="password"
                label={label}
                type="password"
                autoComplete="new-password"
                minLength={8}
                error={error}
            />
            <TextField
                name="password_confirmation"
                label="The same again"
                type="password"
                autoComplete="new-password"
                minLength={8}
            />
        </div>
    );
}
