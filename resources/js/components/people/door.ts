import type { AskedFor } from './AskedApp';

/** A company account people come in with. */
export type Door = 'microsoft' | 'github';

export const doorNames: Record<Door, string> = { microsoft: 'Microsoft', github: 'GitHub' };

/** How far it is: on, tried and waiting for a second person, set up, or off. */
export type DoorState = 'on' | 'waits' | 'untried' | 'off';

/** What the link to its page says. */
export const doorAction: Record<DoorState, string> = {
    on: 'Settings',
    waits: 'Look at it',
    untried: 'Try it',
    off: 'Set it up',
};

/** Who somebody is there. */
export interface Shown {
    name: string;
    email: string;
    /** Their name at GitHub. */
    login: string | null;
}

/** The account in one line: the name people know it by, and the address. */
export const account = ({ login, email }: Pick<Shown, 'login' | 'email'>) => (login ? `@${login}, ${email}` : email);

export interface OwnAccount {
    /** Whether they sign in there already. */
    yours: boolean;
    /** The account they just signed in to there. */
    proven: Shown | null;
    /** Why they can't, if they can't. */
    refused: string | null;
}

/** How a company's people get in through one service, for whoever sets it up. */
export interface Way {
    door: Door;
    organization: { id: number; name: string };
    /** The app that lets people in, once one does. */
    on: {
        id: number;
        /** The company's domain, or its organization at GitHub. */
        named: string;
        app_id: string;
        page: string | null;
        /** Who signs in this way, by what turning it off means for them. */
        comes_in: { back_to_password: string[]; out: string[] };
    } | null;
    /** The one that is to take its place, once it was tried and agreed to. */
    asked: AskedFor | null;
    /** Whether a second person has to agree to an app. */
    second_person: boolean;
    /** Whether an identity provider in the settings is on. */
    in_settings: boolean;
    /** Whether another organization here has it. */
    elsewhere: boolean;
    /** How long the service's word for someone holds. */
    hours: number;
    account: OwnAccount;
}
