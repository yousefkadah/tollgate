import { Link } from '@inertiajs/react';

import type { NeededApproval } from '../../types';
import { Icon } from '../icons';
import { PersonMark } from '../people/Person';
import { aRole, type Role } from '../people/roles';
import { missing, sharesPeople, tooFew } from './needed';

const SHOWN = 6;

/** Every requirement the change doesn't meet yet: the approvals it has, and who can give the rest. */
export default function StillNeeded({ needed, you }: { needed: NeededApproval[]; you: number | undefined }) {
    if (needed.length === 0) return null;
    return (
        <div className="mt-4 text-sm">
            <p className="font-medium">Still needed before delivery</p>
            <ul className="mt-2 space-y-2">
                {needed.map((one, index) => (
                    <Needed key={index} one={one} you={you} />
                ))}
            </ul>
            {sharesPeople(needed) && (
                <p className="mt-2 text-xs text-muted">One approval counts for every line its person is named under.</p>
            )}
        </div>
    );
}

function Needed({ one, you }: { one: NeededApproval; you: number | undefined }) {
    const more = missing(one);
    const problem = tooFew(one);
    const people = [...one.people].sort((a, b) => Number(b.id === you) - Number(a.id === you));
    return (
        <li className="rounded-lg border border-rule bg-paper/60 p-3">
            <div className="flex gap-3">
                <span aria-hidden="true" className="flex shrink-0 gap-1 pt-0.5">
                    {Array.from({ length: one.approvals }, (_, place) =>
                        place < (one.have ?? 0) ? (
                            <span
                                key={place}
                                className="grid size-5 place-items-center rounded-full bg-sign text-white"
                            >
                                <Icon name="check" className="size-3" />
                            </span>
                        ) : (
                            <span key={place} className="size-5 rounded-full border-2 border-dashed border-amber" />
                        ),
                    )}
                </span>
                <p className="min-w-0">
                    {more} more approval{more === 1 ? '' : 's'}
                    {one.role && <> from {aRole(one.role as Role)}</>}, for {one.reason}{' '}
                    <span className="text-muted">
                        ({one.have ?? 0} of {one.approvals}, {one.level} rules)
                    </span>
                </p>
            </div>
            {people.length > 0 && (
                <div className="mt-2.5 flex flex-wrap items-center gap-x-4 gap-y-2">
                    <span className="text-muted">Can give it:</span>
                    {people.slice(0, SHOWN).map(({ id, name }) => (
                        <span key={id} className="flex min-w-0 items-center gap-2">
                            <PersonMark id={id} name={name} size="small" />
                            <span className={id === you ? 'font-medium' : ''}>{id === you ? 'You' : name}</span>
                        </span>
                    ))}
                    {people.length > SHOWN && (
                        <details>
                            <summary className="cursor-pointer text-sign hover:underline">
                                {people.length - SHOWN} more
                            </summary>
                            <span className="text-muted">
                                {people
                                    .slice(SHOWN)
                                    .map(({ name }) => name)
                                    .join(', ')}
                            </span>
                        </details>
                    )}
                </div>
            )}
            {problem && (
                <p className="mt-2.5 flex items-start gap-2">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0 text-stop" />
                    <span>
                        {problem}{' '}
                        <Link href="/people" className="text-sign hover:underline">
                            See who has which role
                        </Link>
                        .
                    </span>
                </p>
            )}
        </li>
    );
}
