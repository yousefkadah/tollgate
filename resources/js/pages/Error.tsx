import { Head, Link } from '@inertiajs/react';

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
                <main className="text-center">
                    <p className="flex items-center justify-center gap-4 text-muted">
                        <span className="border-r border-rule pr-4 text-lg font-semibold text-ink">{error.status}</span>
                        <span className="text-sm">{error.message}</span>
                    </p>
                    <Link href="/runs" className="mt-6 inline-block text-sm text-sign hover:underline">
                        Back to runs
                    </Link>
                </main>
            </div>
        </>
    );
}
