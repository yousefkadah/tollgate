import type { ReactNode } from 'react';

import { Said } from '../Said';
import { agentName } from '../agents';
import { Icon, type IconName } from '../icons';
import type { Told } from '../map/story';
import { Face } from '../teams/Face';
import { type Card, type Cast, type Member, type Role, type State, cardOf } from './cast';

const signs: Record<Role, IconName> = {
    lead: 'team',
    tests: 'lock',
    coder: 'runs',
    reviewer: 'analyze',
    security: 'guard',
    guide: 'rules',
    proof: 'retry',
};

const tones: Record<State, string> = {
    ahead: 'bg-paper text-muted',
    waiting: 'bg-paper text-ink',
    working: 'bg-tint text-sign',
    done: 'bg-good text-ink',
    kept: 'bg-good text-ink',
    failed: 'bg-stop text-white',
    stopped: 'bg-paper text-muted',
    nothing: 'bg-paper text-muted',
};

/** One agent of a task: what it got, what it may change, what it handed over and what it never sees. */
export function Who({
    member,
    state,
    told,
    cast,
    over,
    onClose,
    onward,
}: {
    member: Member;
    /** How it stands at the moment the road shows. */
    state: State;
    told: Told;
    cast: Cast;
    /** Whether nothing more comes of what the road shows. */
    over: boolean;
    onClose: () => void;
    /** What leads to where its work can be read, on a page that has such a place. */
    onward?: (link: NonNullable<Card['link']>) => ReactNode;
}) {
    const shown = state === member.state ? member : { ...member, state, took: null, found: null, why: null };
    const card = cardOf(shown, told, cast, over);
    return (
        <div className="p-4 sm:p-5">
            <div className="flex items-start gap-3">
                <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-rule bg-white">
                    <Face agent={member.agent} className="size-6" />
                </span>
                <div className="min-w-0 flex-1">
                    <h2 className="text-lg leading-snug font-semibold break-words">{member.name}</h2>
                    <p className="text-sm text-muted">{card.does}</p>
                </div>
                <button
                    type="button"
                    onClick={onClose}
                    aria-label="Close"
                    className="-mt-1 -mr-1 flex size-9 shrink-0 items-center justify-center rounded-lg text-muted hover:bg-paper hover:text-ink"
                >
                    <Icon name="close" className="size-4" />
                </button>
            </div>
            <p className="mt-3 flex flex-wrap items-center gap-2 text-xs">
                <span className={`rounded-full px-2.5 py-0.5 font-semibold ${tones[state]}`}>{card.says}</span>
                {member.name !== agentName(member.agent) && (
                    <span className="flex items-center gap-1 text-muted">
                        <Icon name={signs[member.role]} className="size-3.5" />
                        {agentName(member.agent)}
                    </span>
                )}
            </p>
            <dl className="mt-3 text-sm">
                {card.rows.map(({ label, paths, items }) => (
                    <div
                        key={label}
                        className="grid gap-x-3 gap-y-0.5 border-t border-rule py-2 @sm:grid-cols-[6.5rem_1fr]"
                    >
                        <dt className="font-medium">{label}</dt>
                        <dd className="min-w-0 space-y-1 break-words">
                            {paths.length > 0 && (
                                <ul className="flex flex-wrap gap-1.5">
                                    {paths.map((path) => (
                                        <li key={path} className="rounded-md bg-paper px-2 py-0.5 font-mono text-xs">
                                            {path}
                                        </li>
                                    ))}
                                </ul>
                            )}
                            <ul className="space-y-0.5">
                                {items.map((item) => (
                                    <li key={item}>{item}</li>
                                ))}
                            </ul>
                        </dd>
                    </div>
                ))}
            </dl>
            {card.asked && <Words title="What it is asked to do">{card.asked}</Words>}
            {card.said && <Words title="What it said when it was done">{card.said}</Words>}
            {card.link && onward?.(card.link)}
        </div>
    );
}

/** An agent's own words, or those it was given: long ones are folded away. */
function Words({ title, children }: { title: string; children: string }) {
    return (
        <details className="border-t border-rule py-2 text-sm">
            <summary className="cursor-pointer font-medium hover:text-sign">{title}</summary>
            <div className="mt-1.5 max-h-60 overflow-y-auto rounded-lg bg-paper p-3">
                <Said text={children} />
            </div>
        </details>
    );
}
