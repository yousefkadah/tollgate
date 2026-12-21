import { Form, Head, Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import type { SharedProps } from '../types';
import HelperPanel from './helper/Panel';
import { useHelper } from './helper/store';
import { Icon, type IconName } from './icons';

const nav: { href: string; label: string; icon: IconName }[] = [
    { href: '/runs', label: 'Runs', icon: 'runs' },
    { href: '/improvements', label: 'Proposals', icon: 'proposals' },
    { href: '/rule-sets', label: 'Rules', icon: 'rules' },
    { href: '/routes', label: 'Models', icon: 'models' },
    { href: '/metrics', label: 'Metrics', icon: 'metrics' },
    { href: '/integrations', label: 'Integrations', icon: 'integrations' },
    { href: '/exports', label: 'Exports', icon: 'exports' },
    { href: '/notifications', label: 'Notifications', icon: 'notifications' },
];

export default function Layout({ title, children }: { title: string; children: ReactNode }) {
    const page = usePage<SharedProps>();
    const { auth, status, problem, helper } = page.props;
    const { open } = useHelper();

    return (
        <>
            <Head title={title} />
            <div className={`min-h-screen bg-paper font-sans text-ink ${helper && open ? 'lg:pr-96' : ''}`}>
                <header className="border-b border-rule bg-white">
                    <div className="mx-auto flex max-w-6xl flex-wrap items-center gap-x-8 gap-y-2 px-6 py-3">
                        <Link href="/runs" className="flex items-center gap-2 font-semibold tracking-tight text-sign">
                            <svg viewBox="0 0 32 32" aria-hidden="true" className="size-6">
                                <rect width="32" height="32" rx="7" fill="#1B2CC1" />
                                <rect x="5" y="20" width="4" height="8" fill="#fff" />
                                <rect x="7" y="15" width="22" height="5" rx="1" fill="#F2B705" />
                            </svg>
                            Tollgate
                        </Link>
                        <nav className="-mx-1 order-last flex w-full gap-1 overflow-x-auto px-1 text-sm whitespace-nowrap [scrollbar-width:none] sm:order-none sm:w-auto">
                            {nav.map((item) => (
                                <Link
                                    key={item.href}
                                    href={item.href}
                                    className={`flex items-center gap-1.5 rounded-md px-3 py-1.5 ${page.url.startsWith(item.href) ? 'bg-tint font-medium text-sign' : 'text-muted hover:bg-paper hover:text-ink'}`}
                                >
                                    <Icon name={item.icon} />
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
                                <span className="hidden lg:inline">{auth.user.name}</span>
                                <Link
                                    href="/accounts"
                                    className={`flex items-center gap-1.5 rounded-md px-3 py-1.5 whitespace-nowrap ${page.url.startsWith('/accounts') ? 'bg-tint font-medium text-sign' : 'hover:bg-paper hover:text-ink'}`}
                                >
                                    <Icon name="key" />
                                    Your accounts
                                </Link>
                                <button
                                    type="submit"
                                    className="flex items-center gap-1 underline-offset-2 hover:underline"
                                >
                                    <Icon name="logout" className="size-3.5" />
                                    Log out
                                </button>
                            </Form>
                        )}
                    </div>
                </header>
                <main className={`mx-auto max-w-6xl px-6 pt-8 ${helper ? 'pb-24' : 'pb-8'}`}>
                    {status && (
                        <p
                            role="status"
                            className="mb-6 flex items-center gap-2 rounded-lg border border-good bg-good/40 px-4 py-2 text-sm text-ink"
                        >
                            <Icon name="connected" className="size-4 text-sign" />
                            {status}
                        </p>
                    )}
                    {problem && (
                        <p
                            role="alert"
                            className="mb-6 flex items-center gap-2 rounded-lg border border-stop/40 bg-stop/10 px-4 py-2 text-sm text-stop"
                        >
                            <Icon name="warning" className="size-4 shrink-0" />
                            {problem}
                        </p>
                    )}
                    {children}
                </main>
                {helper && <HelperPanel />}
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
    running: 'bg-live/15 text-live-deep',
    awaiting_approval: 'bg-amber text-ink',
    approved: 'bg-good/60 text-ink',
    delivered: 'bg-sign text-white',
    completed: 'bg-good/60 text-ink',
    passed: 'bg-good/60 text-ink',
    allowed: 'bg-good/60 text-ink',
    rejected: 'bg-stop/15 text-stop',
    failed: 'bg-stop/15 text-stop',
    blocked: 'bg-stop text-white',
    declined: 'bg-stop/15 text-stop',
    sent_back: 'bg-amber/25 text-ink',
    pending: 'bg-amber/25 text-ink',
    active: 'bg-sign text-white',
    shadow: 'bg-rule/50 text-ink',
    retired: 'bg-rule/30 text-muted',
    proposed: 'bg-amber/25 text-ink',
    started: 'bg-live/15 text-live-deep',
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
