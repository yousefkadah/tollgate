import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Icon, type IconName } from './icons';

/** A small status dot, pulsing while something is in progress. */
export function Dot({ color, pulse = false, size = 'size-2.5' }: { color: string; pulse?: boolean; size?: string }) {
    return (
        <span className={`relative flex shrink-0 ${size}`} aria-hidden="true">
            {pulse && (
                <span className={`absolute inline-flex size-full animate-ping rounded-full opacity-60 ${color}`} />
            )}
            <span className={`relative inline-flex size-full rounded-full ${color}`} />
        </span>
    );
}

/** A count in a card, with an icon and a line on what it counts. It is a link when given `href`, and filters when given `onClick`. */
export function StatTile({
    icon,
    color,
    label,
    value,
    note,
    active = false,
    href,
    onClick,
}: {
    icon: IconName;
    /** The icon's background, such as `bg-sign`. */
    color: string;
    label: string;
    value: ReactNode;
    note: string;
    active?: boolean;
    href?: string;
    onClick?: () => void;
}) {
    const body = (
        <>
            <span className="flex items-center gap-2 text-xs text-muted">
                <span
                    className={`flex size-6 shrink-0 items-center justify-center rounded-full ${color} ${
                        color === 'bg-amber' || color === 'bg-good' ? 'text-ink' : 'text-white'
                    }`}
                    aria-hidden="true"
                >
                    <Icon name={icon} className="size-3.5" />
                </span>
                {label}
            </span>
            <span className="mt-2 block text-3xl font-semibold tabular-nums">{value}</span>
            <span className="mt-1 block text-xs text-muted">{note}</span>
        </>
    );
    const frame = `flex flex-col items-start rounded-xl border bg-white p-4 text-left shadow-sm ${
        active ? 'border-sign ring-2 ring-sign/20' : 'border-rule'
    }`;
    if (href) {
        return (
            <Link href={href} className={`${frame} transition hover:border-sign hover:shadow`}>
                {body}
            </Link>
        );
    }
    return onClick ? (
        <button type="button" onClick={onClick} aria-pressed={active} className={`${frame} transition hover:shadow`}>
            {body}
        </button>
    ) : (
        <div className={frame}>{body}</div>
    );
}

/** A row of tabs that filter a list, each with its count. */
export function FilterTabs<T extends string>({
    tabs,
    value,
    onChange,
}: {
    tabs: { key: T; label: string; count: number }[];
    value: T;
    onChange: (key: T) => void;
}) {
    return (
        <div className="mb-3 flex flex-wrap gap-1 rounded-lg border border-rule bg-white p-1 text-sm sm:inline-flex">
            {tabs.map((tab) => (
                <button
                    key={tab.key}
                    type="button"
                    onClick={() => onChange(tab.key)}
                    aria-pressed={value === tab.key}
                    className={`rounded-md px-3 py-1.5 ${value === tab.key ? 'bg-sign text-white' : 'text-muted hover:bg-paper hover:text-ink'}`}
                >
                    {tab.label}
                    <span className={`ml-1.5 tabular-nums ${value === tab.key ? 'text-white/80' : 'text-muted'}`}>
                        {tab.count}
                    </span>
                </button>
            ))}
        </div>
    );
}
