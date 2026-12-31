import { Head, usePage } from '@inertiajs/react';
import { type ReactNode, useSyncExternalStore } from 'react';

import type { SharedProps } from '../types';
import AskBar from './helper/AskBar';
import HelperPanel from './helper/Panel';
import { useHelper } from './helper/store';
import { Icon } from './icons';
import { SideMenu, TopBar, useIconsOnly } from './Menu';
import { newVersion } from './newVersion';
import { ChoiceNote } from './projects/Switcher';
import { isShared, useChoiceInAddress } from './projects/choice';

export default function Layout({ title, children }: { title: string; children: ReactNode }) {
    const { url, props } = usePage<SharedProps>();
    const { status, problem, helper } = props;
    useChoiceInAddress();
    const { open } = useHelper();
    const [iconsOnly, toggle] = useIconsOnly();
    const helping = helper !== null && open;
    // The page keeps its room beside the helper.
    const icons = iconsOnly || helping;

    return (
        <>
            <Head title={title} />
            <div
                className={`min-h-screen bg-paper font-sans text-ink lg:pl-16 ${icons ? '' : 'xl:pl-60'} ${helping ? 'lg:pr-96' : ''}`}
            >
                <a
                    href="#content"
                    className="sr-only z-50 rounded-lg bg-sign px-4 py-2 text-sm font-medium text-white focus:not-sr-only focus:fixed focus:top-3 focus:left-3"
                >
                    Skip to the page
                </a>
                <SideMenu icons={icons} toggle={helping ? undefined : toggle} />
                <TopBar />
                <NewVersion />
                <main
                    id="content"
                    className={`mx-auto max-w-6xl px-4 pt-6 sm:px-6 lg:px-8 lg:pt-8 ${helper ? 'pb-24' : 'pb-8'}`}
                >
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
                    <ChoiceNote shared={isShared(url)} />
                    {helper && !open && <AskBar claude={helper.claude} />}
                    {children}
                </main>
                {helper && <HelperPanel />}
            </div>
        </>
    );
}

/** Tollgate was updated under this page, which would lose what someone typed if it loaded itself again. */
function NewVersion() {
    const waits = useSyncExternalStore(newVersion.subscribe, newVersion.waits, () => false);
    if (!waits) return null;
    return (
        <div
            role="status"
            className="sticky top-0 z-30 flex flex-wrap items-center justify-center gap-x-4 gap-y-2 border-b border-amber bg-amber px-4 py-2 text-sm text-ink"
        >
            <p>Tollgate was updated. This page shows nothing new until you load it again.</p>
            <button
                type="button"
                onClick={newVersion.load}
                className="rounded-lg bg-white px-3 py-1.5 font-medium hover:bg-paper"
            >
                Load it again
            </button>
        </div>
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
    awaiting_plan: 'bg-amber text-ink',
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
    stopped: 'bg-rule/50 text-ink',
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

export function Section({
    title,
    children,
    aside,
    id,
}: {
    title: string;
    children: ReactNode;
    aside?: ReactNode;
    /** What a link on the page goes to it by. */
    id?: string;
}) {
    return (
        <section id={id} className="mb-8 scroll-mt-20">
            <div className="mb-3 flex items-baseline justify-between">
                <h2 className="text-sm font-semibold tracking-wide text-muted uppercase">{title}</h2>
                {aside}
            </div>
            {children}
        </section>
    );
}
