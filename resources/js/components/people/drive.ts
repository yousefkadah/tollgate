import { type Door, doorNames } from './door';

/** Who presses the button on the login page, for trying out what happens to them. */
export type Driver = 'new' | 'works_here' | 'left';

/** The stops of the road, in order. */
export const stops = (door: Door) => [
    'Tollgate’s login page',
    `Your company’s ${doorNames[door]}`,
    'A role from you',
    'In Tollgate',
];

export const drivers: { key: Driver; says: string }[] = [
    { key: 'new', says: 'A new colleague' },
    { key: 'works_here', says: 'Someone with a role' },
    { key: 'left', says: 'Someone who left' },
];

export interface Drive {
    /** The stop they wait or end at. */
    at: number;
    /** Which of the two gates let them through. */
    known: boolean;
    role: boolean;
    says: string;
}

const left: Record<Door, string> = {
    microsoft: 'You closed their account at Microsoft',
    github: 'You took them out of your organization at GitHub',
};

/** How far someone gets. `given` is whether somebody in charge gave the new colleague a role. */
export function drive(door: Door, who: Driver, given: boolean, hours: number): Drive {
    if (who === 'left') {
        return {
            at: 1,
            known: false,
            role: false,
            says: `${left[door]}, so they stop there. If they are still signed in here, they are out within ${hours} hours.`,
        };
    }
    if (who === 'works_here') {
        return { at: 3, known: true, role: true, says: 'One press and they are in. They need no password here.' };
    }
    return given
        ? { at: 3, known: true, role: true, says: 'They are in, and may do what their role allows.' }
        : {
              at: 2,
              known: true,
              role: false,
              says: `${doorNames[door]} knows them, but nobody gave them a role yet. They see nothing, and they show up on your dashboard.`,
          };
}
