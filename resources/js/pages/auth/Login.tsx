import { Form, Head } from '@inertiajs/react';

export default function Login({ sso }: { sso: boolean }) {
    return (
        <>
            <Head title="Log in" />
            <div className="flex min-h-screen items-center justify-center bg-paper px-6 font-sans text-ink">
                <main className="w-full max-w-sm">
                    <p className="mb-6 flex items-center gap-2 text-lg font-semibold text-sign">
                        <span aria-hidden className="inline-block h-3.5 w-3.5 rounded-sm bg-sign" />
                        Tollgate
                    </p>
                    <Form
                        action="/login"
                        method="post"
                        className="rounded-lg border border-rule bg-white p-6 shadow-sm"
                    >
                        {({ errors, processing }) => (
                            <>
                                <h1 className="mb-4 text-xl font-semibold">Log in</h1>
                                <label htmlFor="email" className="mb-1 block text-sm font-medium">
                                    Email
                                </label>
                                <input
                                    id="email"
                                    name="email"
                                    type="email"
                                    autoComplete="username"
                                    required
                                    className="mb-1 w-full rounded border border-rule px-3 py-2"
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
                                    className="mb-4 w-full rounded border border-rule px-3 py-2"
                                />
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="w-full rounded bg-sign px-4 py-2 font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                                >
                                    Log in
                                </button>
                                {sso && (
                                    <a
                                        href="/auth/sso/redirect"
                                        className="mt-3 block w-full rounded border border-rule px-4 py-2 text-center font-medium hover:bg-paper"
                                    >
                                        Sign in with single sign-on
                                    </a>
                                )}
                            </>
                        )}
                    </Form>
                </main>
            </div>
        </>
    );
}
