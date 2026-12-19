import { Form, Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { SharedProps } from '../types';

const nav = [
    { href: '/runs', label: 'Runs' },
    { href: '/improvements', label: 'Proposals' },
    { href: '/rule-sets', label: 'Rules' },
    { href: '/routes', label: 'Models' },
    { href: '/metrics', label: 'Metrics' },
    { href: '/integrations', label: 'Integrations' },
];

export default function Layout({ title, children }: { title: string; children: ReactNode }) {
    const page = usePage<SharedProps>();
    const { auth, status } = page.props;

    return (
        <>
            <Head title={title} />
            <div className="min-h-screen bg-paper font-sans text-ink">
                <header className="border-b border-rule bg-white">
                    <div className="mx-auto flex max-w-6xl flex-wrap items-center gap-x-8 gap-y-2 px-6 py-3">
                        <Link href="/runs" className="flex items-center gap-2 font-semibold tracking-tight text-sign">
                            <span aria-hidden className="inline-block h-3 w-3 rounded-sm bg-sign" />
                            Tollgate
                        </Link>
                        <nav className="-mx-1 order-last flex w-full gap-1 overflow-x-auto px-1 text-sm whitespace-nowrap [scrollbar-width:none] sm:order-none sm:w-auto">
                            {nav.map((item) => (
                                <Link
                                    key={item.href}
                                    href={item.href}
                                    className={`rounded px-3 py-1.5 ${page.url.startsWith(item.href) ? 'bg-paper font-medium text-ink' : 'text-muted hover:text-ink'}`}
                                >
                                    {item.label}
                                </Link>
                            ))}
                        </nav>
                        {auth.user && (
                            <Form
                                action="/logout"
                                method="post"
                                className="ml-auto flex items-center gap-3 text-sm text-muted"
                            >
                                <span>{auth.user.name}</span>
                                <button type="submit" className="underline-offset-2 hover:underline">
                                    Log out
                                </button>
                            </Form>
                        )}
                    </div>
                </header>
                <main className="mx-auto max-w-6xl px-6 py-8">
                    {status && (
                        <p
                            role="status"
                            className="mb-6 rounded border border-sign/30 bg-sign/10 px-4 py-2 text-sm text-sign-deep"
                        >
                            {status}
                        </p>
                    )}
                    {children}
                </main>
            </div>
        </>
    );
}

export function Hash({ value, length = 12 }: { value: string | null | undefined; length?: number }) {
    if (!value) return <span className="text-muted">—</span>;
    return (
        <code title={value} className="font-mono text-xs">
            {value.slice(0, length)}
        </code>
    );
}

const statusStyles: Record<string, string> = {
    queued: 'bg-rule/50 text-muted',
    running: 'bg-amber/25 text-ink',
    awaiting_approval: 'bg-amber text-ink',
    approved: 'bg-sign/15 text-sign-deep',
    delivered: 'bg-sign text-white',
    completed: 'bg-sign/15 text-sign-deep',
    passed: 'bg-sign/15 text-sign-deep',
    allowed: 'bg-sign/15 text-sign-deep',
    rejected: 'bg-stop/15 text-stop',
    failed: 'bg-stop/15 text-stop',
    blocked: 'bg-stop text-white',
    pending: 'bg-amber/25 text-ink',
    active: 'bg-sign text-white',
    shadow: 'bg-rule/50 text-ink',
    retired: 'bg-rule/30 text-muted',
    proposed: 'bg-amber/25 text-ink',
    started: 'bg-sign/15 text-sign-deep',
    dismissed: 'bg-rule/30 text-muted',
};

export function Badge({ value }: { value: string }) {
    return (
        <span className={`inline-block rounded px-2 py-0.5 text-xs font-medium ${statusStyles[value] ?? 'bg-rule/50'}`}>
            {value.replace('_', ' ')}
        </span>
    );
}

export function Section({ title, children, aside }: { title: string; children: ReactNode; aside?: ReactNode }) {
    return (
        <section className="mb-8">
            <div className="mb-3 flex items-baseline justify-between">
                <h2 className="text-sm font-semibold tracking-wide text-muted uppercase">{title}</h2>
                {aside}
            </div>
            {children}
        </section>
    );
}
