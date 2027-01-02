import { Link } from '@inertiajs/react';
import { useState } from 'react';

import type { Risk } from '../types';
import { Icon, type IconName } from './icons';
import type { WaitingRef } from './map/system';
import { ago } from './progress';
import { ProjectName } from './projects/Mark';

/** Something this person can act on now. */
export interface Waiting extends WaitingRef {
    title: string;
    /** The project it is about, or the organization whose rules they are. */
    place: string;
    project: number | null;
    tier: Risk['tier'] | null;
    since: string;
}

export const kinds: Record<
    Waiting['kind'],
    { icon: IconName; says: string; action: string; href: (id: number) => string }
> = {
    change: { icon: 'check', says: 'Change to approve', action: 'Review', href: (id) => `/runs/${id}` },
    plan: { icon: 'team', says: 'Plan to start', action: 'Read it', href: (id) => `/runs/${id}` },
    wish: { icon: 'wish', says: 'Plan for your wish', action: 'Correct and start', href: (id) => `/wishes/${id}` },
    own_computer: {
        icon: 'runs',
        says: 'Waits for you and your Claude Code',
        action: 'Start it',
        href: (id) => `/runs/${id}`,
    },
    rules: { icon: 'rules', says: 'Rules to approve', action: 'Read', href: (id) => `/rule-versions/${id}` },
    proposal: { icon: 'proposals', says: 'Proposal', action: 'Decide', href: (id) => `/improvements/${id}` },
    ticket: { icon: 'ticket', says: 'Marked ticket', action: 'Read it', href: () => '/autopilot' },
    lessons: { icon: 'lessons', says: 'Learned on a run', action: 'Decide', href: () => '/lessons' },
    arrival: {
        icon: 'people',
        says: 'Signed in, needs a role',
        action: 'Decide',
        href: () => '/people',
    },
    person: { icon: 'people', says: 'Someone to let in or give a role', action: 'Decide', href: () => '/people' },
    link: { icon: 'chain', says: 'Agreed to: send them their link', action: 'Make it', href: () => '/people' },
    code: { icon: 'key', says: 'Your new role: enter the code', action: 'Enter it', href: () => '/people' },
    sign_in: { icon: 'key', says: 'How people sign in', action: 'Decide', href: () => '/people' },
    route: { icon: 'models', says: 'A model’s new address or key', action: 'Decide', href: () => '/routes' },
    backup: { icon: 'warning', says: 'Backups have stopped', action: 'Look', href: () => '/exports' },
};

const tierStyles: Record<Risk['tier'], string> = {
    low: 'bg-sign/10 text-sign-deep',
    medium: 'bg-amber/20 text-ink',
    high: 'bg-stop/10 text-stop',
};

/** How many of a list show before the rest is asked for. */
const FIRST = 5;

/** What waits for this person, each a press away. `onPoint` is told which one the pointer is on. */
export function WaitingList({ waiting, onPoint }: { waiting: Waiting[]; onPoint?: (item: Waiting | null) => void }) {
    const [all, setAll] = useState(false);
    return (
        <>
            <ul className="divide-y divide-rule">
                {(all ? waiting : waiting.slice(0, FIRST)).map((item) => {
                    const kind = kinds[item.kind];
                    return (
                        <li key={`${item.kind}-${item.id}`}>
                            <Link
                                href={kind.href(item.id)}
                                onMouseEnter={() => onPoint?.(item)}
                                onMouseLeave={() => onPoint?.(null)}
                                className="flex items-center gap-3 px-4 py-3 hover:bg-paper/60"
                            >
                                <span
                                    className="flex size-8 shrink-0 items-center justify-center rounded-full bg-amber/25"
                                    aria-hidden="true"
                                >
                                    <Icon name={kind.icon} className="size-4" />
                                </span>
                                <span className="min-w-0 flex-1">
                                    <span className="line-clamp-2 text-sm font-medium break-words">{item.title}</span>
                                    <span className="mt-0.5 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs text-muted">
                                        {item.project === null ? (
                                            <span>{item.place}</span>
                                        ) : (
                                            <ProjectName id={item.project} name={item.place} />
                                        )}
                                        <span>{kind.says},</span>
                                        <span>{ago(item.since)}</span>
                                        {item.tier && (
                                            <span
                                                className={`rounded px-1.5 py-0.5 font-medium ${tierStyles[item.tier]}`}
                                            >
                                                {item.tier} risk
                                            </span>
                                        )}
                                    </span>
                                </span>
                                <span className="flex shrink-0 items-center gap-1 text-sm font-medium text-sign">
                                    {kind.action}
                                    <Icon name="arrow" className="size-4" />
                                </span>
                            </Link>
                        </li>
                    );
                })}
            </ul>
            {waiting.length > FIRST && (
                <button
                    type="button"
                    onClick={() => setAll(!all)}
                    className="px-4 py-3 text-sm font-medium text-sign underline-offset-2 hover:underline"
                >
                    {all ? 'Show fewer' : `Show all ${waiting.length}`}
                </button>
            )}
        </>
    );
}
