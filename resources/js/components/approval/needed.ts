import { aRole, type Role } from '../people/roles';
import type { NeededApproval } from '../../types';

/** How many approvals a requirement still misses. */
export const missing = (one: NeededApproval) => one.approvals - (one.have ?? 0);

/** Whether the approval of `you` is the last one the change waits for. */
export const lastIsYours = (needed: NeededApproval[], you: number | undefined) =>
    needed.length > 0 && needed.every((one) => missing(one) === 1 && one.people.some(({ id }) => id === you));

/** What stands in the way when too few people are left to give it, or null. */
export function tooFew(one: NeededApproval): string | null {
    const able = one.people.length;
    const short = missing(one) - able;
    if (short <= 0) return null;
    const left =
        able === 0
            ? 'Nobody can give it now.'
            : `Only ${able === 1 ? 'one person' : `${able} people`} can give it now, and ${missing(one)} are needed.`;
    const who = one.role ? `${aRole(one.role as Role)} who sees` : 'someone who approves changes and sees';
    const add = short === 1 ? `${who} this project` : `${short} people, each ${who} this project`;
    return `${left} Add ${add}. Whoever started the run counts only if the rules say so.`;
}

/** Whether one approval can fill a place in more than one of them. */
export function sharesPeople(needed: NeededApproval[]) {
    const seen = needed.flatMap(({ people }) => people.map(({ id }) => id));
    return new Set(seen).size < seen.length;
}
