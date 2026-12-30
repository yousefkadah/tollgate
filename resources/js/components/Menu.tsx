import { Form, Link, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import type { SharedProps } from '../types';
import { GuideBar } from './guide';
import { Icon, type IconName } from './icons';
import { TollgateLogo } from './logos';
import { Switcher } from './projects/Switcher';
import { useChoice } from './projects/choice';

interface Item {
    href: string;
    label: string;
    icon: IconName;
    /** Other pages that belong to it, by the start of their address. */
    also?: string[];
}

const menu: { label: string | null; items: Item[] }[] = [
    {
        label: null,
        items: [
            { href: '/dashboard', label: 'Dashboard', icon: 'dashboard' },
            { href: '/runs', label: 'Runs', icon: 'runs' },
            { href: '/improvements', label: 'Proposals', icon: 'proposals' },
            { href: '/lessons', label: 'Lessons', icon: 'lessons' },
            { href: '/harness', label: 'Harness', icon: 'harness' },
            { href: '/structure', label: 'Structure', icon: 'structure' },
            { href: '/security', label: 'Security', icon: 'guard' },
            { href: '/autopilot', label: 'Autopilot', icon: 'autopilot' },
        ],
    },
    {
        label: 'Set up',
        items: [
            { href: '/projects', label: 'Projects', icon: 'folder', also: ['/organizations'] },
            { href: '/people', label: 'People', icon: 'people' },
            { href: '/rule-sets', label: 'Rules', icon: 'rules', also: ['/rule-versions', '/rule-drafts'] },
            { href: '/routes', label: 'Models', icon: 'models' },
            { href: '/integrations', label: 'Integrations', icon: 'integrations' },
            { href: '/notifications', label: 'Notifications', icon: 'notifications' },
        ],
    },
    {
        label: 'Look back',
        items: [
            { href: '/metrics', label: 'Metrics', icon: 'metrics' },
            { href: '/activity', label: 'Activity', icon: 'activity' },
            { href: '/exports', label: 'Exports', icon: 'exports' },
        ],
    },
];

/** How much of the menu shows: whole, only its icons, or whole once the window is wide enough. */
type Look = 'whole' | 'icons' | 'fits';

const words: Record<Look, string> = { whole: '', icons: 'sr-only', fits: 'sr-only xl:not-sr-only' };
const only: Record<Look, string> = { whole: '', icons: 'hidden', fits: 'hidden xl:block' };
const row: Record<Look, string> = {
    whole: 'gap-3 px-3',
    icons: 'justify-center',
    fits: 'justify-center xl:justify-start xl:gap-3 xl:px-3',
};

export function Brand({ look = 'whole' }: { look?: Look }) {
    return (
        <Link href="/dashboard" className="flex items-center gap-2.5 font-semibold tracking-tight text-sign">
            <TollgateLogo />
            <span className={words[look]}>Tollgate</span>
        </Link>
    );
}

function Entry({ item, look, onChoose }: { item: Item; look: Look; onChoose?: () => void }) {
    const { url } = usePage();
    const { to } = useChoice();
    const here = [item.href, ...(item.also ?? [])].some((start) => url.startsWith(start));
    return (
        <li>
            <Link
                href={to(item.href)}
                onClick={onChoose}
                title={item.label}
                aria-current={here ? 'page' : undefined}
                className={`flex h-10 items-center rounded-lg text-sm ${row[look]} ${
                    here ? 'bg-tint font-medium text-sign' : 'text-muted hover:bg-paper hover:text-ink'
                }`}
            >
                <Icon name={item.icon} className="size-5 shrink-0" />
                <span className={words[look]}>{item.label}</span>
            </Link>
        </li>
    );
}

/** The pages, how far the setup is while it isn't finished, and the person. */
function Entries({ look, onChoose }: { look: Look; onChoose?: () => void }) {
    const { props, url } = usePage<SharedProps>();
    const { auth, guide } = props;
    const next = guide?.steps.find((step) => step.state === 'current');
    return (
        <>
            <nav aria-label="Main" className="flex-1 overflow-y-auto px-3 py-4 [scrollbar-width:thin]">
                {menu.map((group, index) => (
                    <div key={group.label ?? 'work'} className={index > 0 ? 'mt-5' : ''}>
                        {group.label && (
                            <p className={`mb-1 px-3 text-xs font-medium text-muted ${only[look]}`}>{group.label}</p>
                        )}
                        <ul className="space-y-0.5">
                            {group.items.map((item) => (
                                <Entry key={item.href} item={item} look={look} onChoose={onChoose} />
                            ))}
                        </ul>
                    </div>
                ))}
            </nav>
            {guide && next && !url.startsWith('/dashboard') && (
                <Link
                    href="/dashboard"
                    onClick={onChoose}
                    className={`mx-3 mb-3 rounded-xl border border-rule p-3 hover:border-sign ${only[look]}`}
                >
                    <span className="mb-2 flex justify-between text-xs">
                        <span className="font-medium">Set up Tollgate</span>
                        <span className="text-muted tabular-nums">
                            {guide.done} of {guide.of}
                        </span>
                    </span>
                    <GuideBar guide={guide} />
                    <span className="mt-2 block truncate text-xs text-muted">Next: {next.title}</span>
                </Link>
            )}
            {auth.user && (
                <div className="border-t border-rule px-3 py-3">
                    <ul className="space-y-0.5">
                        <Entry
                            item={{ href: '/accounts', label: 'Your accounts', icon: 'key' }}
                            look={look}
                            onChoose={onChoose}
                        />
                        <Entry
                            item={{ href: '/you', label: 'Your sign-in', icon: 'lock' }}
                            look={look}
                            onChoose={onChoose}
                        />
                    </ul>
                    <Form action="/logout" method="post" className={`mt-1 flex h-10 items-center ${row[look]}`}>
                        <span className={`min-w-0 flex-1 ${only[look]}`}>
                            <span className="block truncate text-sm font-medium">{auth.user.name}</span>
                            <span className="block truncate text-xs text-muted">{auth.user.email}</span>
                        </span>
                        <button
                            type="submit"
                            title="Log out"
                            className="flex size-9 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-paper hover:text-ink"
                        >
                            <Icon name="logout" className="size-5" />
                            <span className="sr-only">Log out</span>
                        </button>
                    </Form>
                </div>
            )}
        </>
    );
}

const REMEMBERED = 'tollgate.menu';

/** Whether this browser keeps the menu to its icons, and a way to change that. */
export function useIconsOnly(): [boolean, () => void] {
    const [icons, setIcons] = useState(() => {
        try {
            return localStorage.getItem(REMEMBERED) === 'icons';
        } catch {
            return false;
        }
    });
    const toggle = () => {
        setIcons(!icons);
        try {
            localStorage.setItem(REMEMBERED, icons ? 'whole' : 'icons');
        } catch {
            // A browser that keeps nothing shows the whole menu on the next page.
        }
    };
    return [icons, toggle];
}

/** The menu down the left side, on anything wider than a tablet held upright. It can't be toggled without `toggle`. */
export function SideMenu({ icons, toggle }: { icons: boolean; toggle?: () => void }) {
    const look = icons ? 'icons' : 'fits';
    return (
        <aside
            className={`fixed inset-y-0 left-0 z-20 hidden w-16 flex-col border-r border-rule bg-white lg:flex ${icons ? '' : 'xl:w-60'}`}
        >
            <div
                className={`flex shrink-0 items-center justify-center gap-2 pt-4 ${icons ? 'flex-col' : 'xl:justify-between xl:pr-3 xl:pl-6'}`}
            >
                <Brand look={look} />
                {toggle && (
                    <button
                        type="button"
                        onClick={toggle}
                        aria-expanded={!icons}
                        title={icons ? 'Show the menu' : 'Show only icons'}
                        className="hidden size-9 items-center justify-center rounded-lg text-muted hover:bg-paper hover:text-ink xl:flex"
                    >
                        <Icon name="sidebar" className="size-5" />
                        <span className="sr-only">{icons ? 'Show the menu' : 'Show only icons'}</span>
                    </button>
                )}
            </div>
            <div className="px-3 pt-4 empty:hidden">
                <Switcher look={look} />
            </div>
            <Entries look={look} />
        </aside>
    );
}

/** The bar on a small screen, with a button that slides the menu in. */
export function TopBar() {
    const [open, setOpen] = useState(false);
    return (
        <header className="sticky top-0 z-20 flex items-center gap-2 border-b border-rule bg-white px-3 py-2 lg:hidden">
            <button
                type="button"
                onClick={() => setOpen(true)}
                aria-expanded={open}
                className="flex size-11 items-center justify-center rounded-lg hover:bg-paper"
            >
                <Icon name="menu" className="size-6" />
                <span className="sr-only">Open the menu</span>
            </button>
            <Brand />
            <div className="ml-auto">
                <Switcher look="bar" />
            </div>
            {open && <Drawer close={() => setOpen(false)} />}
        </header>
    );
}

function Drawer({ close }: { close: () => void }) {
    const dialog = useRef<HTMLDialogElement>(null);
    useEffect(() => {
        const shown = dialog.current;
        shown?.showModal();
        return () => shown?.close();
    }, []);
    return (
        <dialog
            ref={dialog}
            aria-label="Menu"
            onClose={close}
            onClick={(event) => {
                if (event.target === dialog.current) close();
            }}
            className="m-0 mr-auto h-dvh max-h-none w-72 max-w-[85vw] bg-white p-0 text-ink shadow-2xl backdrop:bg-ink/40"
        >
            <div className="flex h-full flex-col">
                <div className="flex items-center justify-between py-2 pr-2 pl-5">
                    <Brand />
                    <button
                        type="button"
                        onClick={close}
                        className="flex size-11 items-center justify-center rounded-lg text-muted hover:bg-paper hover:text-ink"
                    >
                        <Icon name="close" className="size-5" />
                        <span className="sr-only">Close the menu</span>
                    </button>
                </div>
                <Entries look="whole" onChoose={close} />
            </div>
        </dialog>
    );
}
