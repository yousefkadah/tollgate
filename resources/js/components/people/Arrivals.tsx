import { router } from '@inertiajs/react';
import { useState } from 'react';

import { Icon } from '../icons';
import { ago } from '../progress';
import { PersonMark } from './Person';
import { Doors, RolePicker } from './RoleCards';
import { type Door, account, doorNames } from './door';
import { type May, type Role, aRole } from './roles';

/** Someone who signed in with a company account and has no role here. */
export interface Arrival {
    id: number;
    door: Door;
    name: string;
    email: string;
    /** Their name at GitHub. */
    login: string | null;
    /** Whether their account belongs to another company. */
    guest: boolean;
    seen: string;
    turned_away: boolean;
}

/** Who waits at the door, and what whoever is in charge can do about it. */
export default function Arrivals({ arrivals, roles, second }: { arrivals: Arrival[]; roles: May[]; second: Role[] }) {
    const waiting = arrivals.filter((one) => !one.turned_away);
    const away = arrivals.filter((one) => one.turned_away);
    return (
        <>
            {waiting.length > 0 && (
                <div className="mb-5">
                    <h3 className="mb-2 text-sm font-semibold text-muted">Wait for a role from you</h3>
                    <ul className="space-y-3">
                        {waiting.map((one) => (
                            <AtTheDoor key={one.id} arrival={one} roles={roles} second={second} />
                        ))}
                    </ul>
                </div>
            )}
            {away.length > 0 && (
                <details className="mb-5 text-sm">
                    <summary className="cursor-pointer text-muted">
                        {away.length === 1 ? '1 person you turned away' : `${away.length} people you turned away`}
                    </summary>
                    <ul className="mt-3 space-y-3">
                        {away.map((one) => (
                            <AtTheDoor key={one.id} arrival={one} roles={roles} second={second} />
                        ))}
                    </ul>
                </details>
            )}
        </>
    );
}

function AtTheDoor({ arrival, roles, second }: { arrival: Arrival; roles: May[]; second: Role[] }) {
    const [role, setRole] = useState<Role | null>(null);
    const asks = role !== null && second.includes(role);
    return (
        <li
            className={`rounded-xl border bg-white p-4 shadow-sm ${arrival.turned_away ? 'border-rule' : 'border-amber'}`}
        >
            <div className="flex flex-wrap items-center gap-3">
                <PersonMark id={arrival.id} name={arrival.name} />
                <div className="min-w-0 flex-1 basis-56 text-sm">
                    <p className="font-medium break-words">{arrival.name}</p>
                    <p className="break-all text-muted">{account(arrival)}</p>
                    <p className="text-muted">
                        {arrival.guest && <span className="font-medium text-ink">From another company. </span>}
                        Signed in with {doorNames[arrival.door]} {ago(arrival.seen)}.
                    </p>
                </div>
                {role === null && (
                    <div className="flex flex-wrap gap-2">
                        <button
                            type="button"
                            onClick={() => setRole('engineer')}
                            className="flex min-h-9 items-center gap-1.5 rounded-lg bg-sign px-3.5 text-sm font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name="people" />
                            {arrival.turned_away ? 'Give a role after all' : 'Give a role'}
                        </button>
                        {!arrival.turned_away && (
                            <button
                                type="button"
                                onClick={() => router.delete(`/arrivals/${arrival.id}`, { preserveScroll: true })}
                                className="min-h-9 rounded-lg border border-rule px-3.5 text-sm font-medium hover:border-stop hover:text-stop"
                            >
                                Turn away
                            </button>
                        )}
                    </div>
                )}
            </div>
            {role !== null && (
                <div className="mt-4 space-y-4 border-t border-rule pt-4">
                    <RolePicker name={`arrival-${arrival.id}`} roles={roles} value={role} onChange={setRole} />
                    <Doors may={roles.find((may) => may.role === role)!} />
                    {asks && (
                        <p className="flex items-start gap-2 text-sm">
                            <Icon name="waiting" className="mt-0.5 size-4 shrink-0" />
                            Someone else who approves rules has to agree first, and tells {arrival.name} a code.
                        </p>
                    )}
                    <div className="flex flex-wrap gap-2">
                        <button
                            type="button"
                            onClick={() => router.post(`/arrivals/${arrival.id}/membership`, { role })}
                            className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-5 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                        >
                            <Icon name={asks ? 'send' : 'check'} />
                            {asks ? 'Ask for it' : `Let them in as ${aRole(role)}`}
                        </button>
                        <button
                            type="button"
                            onClick={() => setRole(null)}
                            className="min-h-10 rounded-lg px-4 text-sm font-medium text-muted hover:text-ink"
                        >
                            Cancel
                        </button>
                    </div>
                </div>
            )}
        </li>
    );
}
