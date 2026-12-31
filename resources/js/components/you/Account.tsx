import { Form, Link, usePage } from '@inertiajs/react';
import { useEffect, useId, useRef, useState } from 'react';

import { useAway } from '../away';
import { Icon, type IconName } from '../icons';
import { PersonMark } from '../people/Person';

interface Somebody {
    id: number;
    name: string;
    email: string;
}

type Look = 'whole' | 'icons' | 'fits';

const pages: { href: string; label: string; icon: IconName }[] = [
    { href: '/accounts', label: 'Your accounts', icon: 'key' },
    { href: '/you', label: 'Your sign-in', icon: 'lock' },
];

const on = (url: string, href: string) => url.split(/[?#]/)[0] === href;

/** Who is logged in, with what is about them alone behind three dots. */
export function Account({ user, look, onChoose }: { user: Somebody; look: Look; onChoose?: () => void }) {
    const { url } = usePage();
    const [open, setOpen] = useState(false);
    const place = useRef<HTMLDivElement>(null);
    const button = useRef<HTMLButtonElement>(null);
    const options = useId();
    useAway(open, place, () => setOpen(false));
    const here = pages.some((page) => on(url, page.href));
    const words = { whole: '', icons: 'hidden', fits: 'hidden xl:block' }[look];
    const mark = { whole: 'hidden', icons: '', fits: 'xl:hidden' }[look];
    return (
        <div
            ref={place}
            // The options come after the button for the keyboard, and stand above it on a phone.
            className="relative flex flex-col-reverse border-t border-rule p-3"
            onKeyDown={(event) => {
                if (event.key !== 'Escape' || !open) return;
                event.stopPropagation();
                event.preventDefault();
                setOpen(false);
                button.current?.focus();
            }}
        >
            <button
                ref={button}
                type="button"
                onClick={() => setOpen(!open)}
                aria-expanded={open}
                aria-controls={open ? options : undefined}
                title={look === 'whole' ? undefined : user.name}
                className={`flex min-h-11 w-full items-center gap-2 rounded-lg text-left ${
                    { whole: 'px-3', icons: 'justify-center', fits: 'justify-center xl:justify-start xl:px-3' }[look]
                } ${open || here ? 'bg-tint' : 'hover:bg-paper'}`}
            >
                <span className={mark}>
                    <PersonMark id={user.id} name={user.name} />
                </span>
                <span className={`min-w-0 flex-1 ${words}`}>
                    <span className="block truncate text-sm font-medium">{user.name}</span>
                    <span className="block truncate text-xs text-muted">{user.email}</span>
                </span>
                <Icon name="more" className={`size-5 shrink-0 text-muted ${words}`} />
                <span className="sr-only">More about you</span>
            </button>
            {open && (
                <Options
                    id={options}
                    user={user}
                    look={look}
                    close={() => {
                        setOpen(false);
                        onChoose?.();
                    }}
                />
            )}
        </div>
    );
}

/** What someone can do about themselves. It covers nothing of the menu it belongs to. */
export function Options({ id, user, look, close }: { id?: string; user: Somebody; look: Look; close: () => void }) {
    const { url } = usePage();
    const panel = useRef<HTMLDivElement>(null);
    // Safari leaves the focus where it was when a button is pressed, and Escape is heard only here.
    useEffect(() => panel.current?.focus(), []);
    const option = 'flex h-11 w-full items-center gap-3 rounded-lg px-3 text-left text-sm';
    return (
        <div
            ref={panel}
            id={id}
            role="group"
            aria-label="About you"
            tabIndex={-1}
            className={`outline-none ${
                look === 'whole'
                    ? 'mb-2 border-b border-rule pb-2'
                    : 'absolute bottom-3 left-full z-40 ml-2 w-60 rounded-xl border border-rule bg-white p-1.5 shadow-xl'
            }`}
        >
            {look !== 'whole' && (
                <p className={`border-b border-rule px-3 pt-1.5 pb-2.5 ${look === 'fits' ? 'xl:hidden' : ''}`}>
                    <span className="block truncate text-sm font-medium">{user.name}</span>
                    <span className="block truncate text-xs text-muted">{user.email}</span>
                </p>
            )}
            <ul className="space-y-0.5">
                {pages.map((page) => {
                    const here = on(url, page.href);
                    return (
                        <li key={page.href}>
                            <Link
                                href={page.href}
                                onClick={close}
                                aria-current={here ? 'page' : undefined}
                                className={`${option} ${here ? 'bg-tint font-medium text-sign' : 'hover:bg-paper'}`}
                            >
                                <Icon name={page.icon} className="size-5 shrink-0 text-muted" />
                                {page.label}
                            </Link>
                        </li>
                    );
                })}
                <li>
                    <Form action="/logout" method="post">
                        <button type="submit" className={`${option} hover:bg-paper`}>
                            <Icon name="logout" className="size-5 shrink-0 text-muted" />
                            Log out
                        </button>
                    </Form>
                </li>
            </ul>
        </div>
    );
}
