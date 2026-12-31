import { setSystemLogo } from '../logos';
import { type Service, services } from './services';

/** A system the company built itself, as whoever runs this Tollgate introduced it. */
export interface KnownSystem {
    name: string;
    /** Where it describes its API, or its server for AI tools. */
    address: string;
    /** Where its logo is, if they gave one. */
    logo: string | null;
}

const unnamed = services.own_system;
let known: KnownSystem | null = null;

/** What the company's own system is called, where Tollgate knows that. */
export const systemName = () => known?.name;

/** The name of the system at `address`, if it is the one Tollgate knows. */
export const nameAt = (address: string | null | undefined) => (known?.address === address ? known?.name : undefined);

const named = (name: string): Service => ({
    ...unnamed,
    name,
    within: name,
    purpose: 'Tickets and tasks a run can start from',
    // Nobody has to type it.
    address: undefined,
    how: `In ${name}, make a key for its API or for AI tools. Tollgate sees what the key’s owner sees, so take someone who sees the team’s tasks.`,
    // One press goes there, so its tile says whose tasks Tollgate will see.
    signIn: { needs: unnamed.signIn?.sees, sees: unnamed.signIn?.sees },
});

/** Has every page name the company's own system and show its logo as it does for any service. */
export function introduce(system: unknown) {
    known = (system as KnownSystem | null | undefined) ?? null;
    services.own_system = known ? named(known.name) : unnamed;
    setSystemLogo(known?.logo ?? null);
}
