import type { IconName } from '../icons';

export type Role = 'chief_engineer' | 'rule_approver' | 'engineer' | 'viewer' | 'auditor';

/** What a role may do, as the server's own checks answer. */
export interface May {
    role: Role;
    sees_every_project: boolean;
    starts_runs: boolean;
    approves_changes: boolean;
    proposes_rules: boolean;
    approves_rules: boolean;
    manages_integrations: boolean;
    manages_people: boolean;
    reads_activity: boolean;
}

export const roleNames: Record<Role, string> = {
    chief_engineer: 'Chief engineer',
    rule_approver: 'Rule approver',
    engineer: 'Engineer',
    viewer: 'Viewer',
    auditor: 'Auditor',
};

export const roleNotes: Record<Role, string> = {
    chief_engineer: 'Sets everything up, writes the rules and lets people in.',
    rule_approver: 'The second person who agrees to rules, people and models.',
    engineer: 'Gives agents work and approves their changes.',
    viewer: 'Looks at runs and rules, and changes nothing.',
    auditor: 'Reads the whole record, and changes nothing.',
};

/** `a chief engineer`, `an engineer`. */
export const aRole = (role: Role) => `${/^[ae]/i.test(roleNames[role]) ? 'an' : 'a'} ${roleNames[role].toLowerCase()}`;

export const abilities: { key: Exclude<keyof May, 'role'>; icon: IconName; says: string }[] = [
    { key: 'starts_runs', icon: 'runs', says: 'Start runs' },
    { key: 'approves_changes', icon: 'check', says: 'Approve changes' },
    { key: 'proposes_rules', icon: 'edit', says: 'Write rules' },
    { key: 'approves_rules', icon: 'rules', says: 'Approve rules' },
    { key: 'manages_integrations', icon: 'integrations', says: 'Connect services' },
    { key: 'manages_people', icon: 'people', says: 'Let people in' },
    { key: 'reads_activity', icon: 'activity', says: 'Read who did what' },
    { key: 'sees_every_project', icon: 'layers', says: 'See every project' },
];

export interface Stop {
    key: 'you' | 'second' | 'link' | 'in';
    icon: IconName;
    title: string;
    says: string;
    /** Whether this stop is passed without anyone doing anything. */
    skipped?: boolean;
    /** Whether somebody else has to act here. */
    waits?: boolean;
}

/** How someone new comes in, from asking them to their first day. */
export function wayIn(role: Role, second: boolean): Stop[] {
    return [
        { key: 'you', icon: 'send', title: 'You ask them in', says: `As ${aRole(role)}` },
        second
            ? {
                  key: 'second',
                  icon: 'rules',
                  title: 'A second person agrees',
                  says: 'Someone else who approves rules. They tell them a code',
                  waits: true,
              }
            : {
                  key: 'second',
                  icon: 'rules',
                  title: 'Nobody else is needed',
                  says: 'This role has no say in changes, rules or people, or you work alone',
                  skipped: true,
              },
        {
            key: 'link',
            icon: 'chain',
            title: 'You send them the link',
            says: 'It works once, for 7 days',
            waits: false,
        },
        {
            key: 'in',
            icon: 'connected',
            title: 'They are in',
            says: second ? 'With the link and the code' : 'They choose their own password',
        },
    ];
}

/** Two letters for a person without a picture. */
export function initials(name: string): string {
    const words = name.trim().split(/\s+/).filter(Boolean);
    if (words.length === 0) return '?';
    const [first, second = ''] = Array.from(words[0]);
    const last = words.length > 1 ? Array.from(words[words.length - 1])[0] : second;
    return `${first}${last}`.toUpperCase();
}

/** Dark enough under white letters, and each apart from the others. */
const colors = ['#1b2cc1', '#0b6e6e', '#7a3e9d', '#9a4a00', '#0f5fa8', '#a32a5b', '#3d6b1f', '#5b4636'];

export const personColor = (id: number) => colors[id % colors.length];
