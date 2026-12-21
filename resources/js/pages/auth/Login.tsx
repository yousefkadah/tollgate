import { Form, Head, usePage } from '@inertiajs/react';

import { Icon, type IconName } from '../../components/icons';
import type { SharedProps } from '../../types';

const promises: { icon: IconName; text: string }[] = [
    { icon: 'rules', text: 'One set of rules for every agent and repository' },
    { icon: 'guard', text: 'Each agent runs in a sandbox, and Tollgate checks its work itself' },
    { icon: 'check', text: 'Only the exact change a person approved is delivered' },
];

export default function Login({ sso, fresh, program }: { sso: boolean; fresh: boolean; program: string }) {
    const { status } = usePage<SharedProps>().props;

    return (
        <>
            <Head title="Log in" />
            <div className="grid min-h-screen bg-paper font-sans text-ink lg:grid-cols-2">
                <aside className="hidden flex-col justify-between bg-sign p-12 text-white lg:flex">
                    <p className="flex items-center gap-2.5 text-lg font-semibold">
                        <svg viewBox="0 0 32 32" aria-hidden="true" className="size-8">
                            <rect width="32" height="32" rx="7" fill="#091540" />
                            <rect x="5" y="20" width="4" height="8" fill="#fff" />
                            <rect x="7" y="15" width="22" height="5" rx="1" fill="#F2B705" />
                        </svg>
                        Tollgate
                    </p>
                    <div>
                        <h2 className="max-w-md text-4xl leading-tight font-semibold">
                            Agents write the code. You approve the exact change.
                        </h2>
                        <ul className="mt-8 space-y-4">
                            {promises.map((promise) => (
                                <li key={promise.icon} className="flex items-center gap-3 text-white/90">
                                    <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-white/15">
                                        <Icon name={promise.icon} className="size-5" />
                                    </span>
                                    {promise.text}
                                </li>
                            ))}
                        </ul>
                    </div>
                    <p className="text-sm text-white/70">Open source, under the Apache License 2.0.</p>
                </aside>
                <main className="flex items-center justify-center px-6 py-12">
                    <div className="w-full max-w-sm">
                        <p className="mb-6 flex items-center gap-2 text-lg font-semibold text-sign lg:hidden">
                            <svg viewBox="0 0 32 32" aria-hidden="true" className="size-7">
                                <rect width="32" height="32" rx="7" fill="#1B2CC1" />
                                <rect x="5" y="20" width="4" height="8" fill="#fff" />
                                <rect x="7" y="15" width="22" height="5" rx="1" fill="#F2B705" />
                            </svg>
                            Tollgate
                        </p>
                        {status && (
                            <p role="status" className="mb-4 rounded-lg border border-rule bg-white px-4 py-3 text-sm">
                                {status}
                            </p>
                        )}
                        {fresh && !sso && (
                            <div className="mb-4 flex items-start gap-3 rounded-xl border-2 border-amber bg-white p-4 text-sm shadow-sm">
                                <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-amber text-ink">
                                    <Icon name="terminal" />
                                </span>
                                <p>
                                    <span className="font-medium">Nobody has an account here yet.</span> In a terminal,
                                    in the folder Tollgate runs from, type{' '}
                                    <code className="font-mono text-sign">{program} tollgate:setup</code> and open the
                                    link it prints.
                                </p>
                            </div>
                        )}
                        <Form
                            action="/login"
                            method="post"
                            className="rounded-xl border border-rule bg-white p-6 shadow-sm"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <h1 className="text-xl font-semibold">Log in</h1>
                                    <p className="mt-1 mb-5 text-sm text-muted">
                                        Welcome back. Sign in to the console.
                                    </p>
                                    <label htmlFor="email" className="mb-1 block text-sm font-medium">
                                        Email
                                    </label>
                                    <input
                                        id="email"
                                        name="email"
                                        type="email"
                                        autoComplete="username"
                                        required
                                        className="mb-1 w-full rounded-lg border border-rule px-3 py-2 focus:border-sign"
                                    />
                                    {errors.email && <p className="mb-2 text-sm text-stop">{errors.email}</p>}
                                    <label htmlFor="password" className="mt-3 mb-1 block text-sm font-medium">
                                        Password
                                    </label>
                                    <input
                                        id="password"
                                        name="password"
                                        type="password"
                                        autoComplete="current-password"
                                        required
                                        className="mb-5 w-full rounded-lg border border-rule px-3 py-2 focus:border-sign"
                                    />
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="w-full rounded-lg bg-sign px-4 py-2.5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                                    >
                                        Log in
                                    </button>
                                    {sso && (
                                        <a
                                            href="/auth/sso/redirect"
                                            className="mt-3 flex w-full items-center justify-center gap-2 rounded-lg border border-rule px-4 py-2.5 font-medium hover:bg-paper"
                                        >
                                            <Icon name="key" />
                                            Sign in with single sign-on
                                        </a>
                                    )}
                                </>
                            )}
                        </Form>
                    </div>
                </main>
            </div>
        </>
    );
}
