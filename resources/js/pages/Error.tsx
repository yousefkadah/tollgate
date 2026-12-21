import { Head, Link } from '@inertiajs/react';

import { Icon } from '../components/icons';

interface Props {
    error: {
        status: number;
        message: string;
    };
}

export default function Error({ error }: Props) {
    return (
        <>
            <Head title={`${error.status} ${error.message}`} />
            <div className="flex min-h-screen items-center justify-center bg-paper px-6 font-sans text-ink">
                <main className="w-full max-w-sm rounded-xl border border-rule bg-white p-8 text-center shadow-sm">
                    <span
                        className={`mx-auto flex size-12 items-center justify-center rounded-full ${
                            error.status >= 500 ? 'bg-stop text-white' : 'bg-tint text-sign'
                        }`}
                        aria-hidden="true"
                    >
                        <Icon
                            name={error.status === 404 ? 'analyze' : error.status === 403 ? 'blocked' : 'warning'}
                            className="size-6"
                        />
                    </span>
                    <p className="mt-4 text-4xl font-semibold tabular-nums">{error.status}</p>
                    <p className="mt-1 text-sm text-muted">{error.message}</p>
                    <Link
                        href="/dashboard"
                        className="mt-6 inline-flex items-center gap-1.5 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep"
                    >
                        Back to the dashboard
                        <Icon name="arrow" className="size-4" />
                    </Link>
                </main>
            </div>
        </>
    );
}
