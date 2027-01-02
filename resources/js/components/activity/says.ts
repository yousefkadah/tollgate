import type { IconName } from '../icons';
import { systemName } from '../integrations/known';
import { type Door, doorNames } from '../people/door';
import { type Role, aRole, roleNames } from '../people/roles';
import { NOT_CHECKED } from '../security/types';

export type About = 'runs' | 'rules' | 'people' | 'projects' | 'connections';

export interface Named {
    id: number;
    name: string;
}

export interface Entry {
    key: string;
    at: string;
    about: About | null;
    kind: string;
    /** Nobody for whoever runs Tollgate at its terminal, or for Tollgate itself. */
    by: Named | null;
    /** The second person, where one agreed. */
    approved_by: Named | null;
    project: Named | null;
    run: number | null;
    /** What the run is called. */
    title: string | null;
    detail: Record<string, unknown>;
}

export const abouts: { key: About; label: string; icon: IconName }[] = [
    { key: 'runs', label: 'Runs', icon: 'runs' },
    { key: 'rules', label: 'Rules', icon: 'rules' },
    { key: 'people', label: 'People', icon: 'people' },
    { key: 'projects', label: 'Projects', icon: 'folder' },
    { key: 'connections', label: 'Connections and models', icon: 'integrations' },
];

export interface Said {
    icon: IconName;
    /** What they did, to follow their name. */
    text: string;
    /** In their own words, or what else there is to know. */
    more?: string;
    /** Whether it let something through, or turned something away. */
    tone?: 'yes' | 'no';
    href?: string;
}

type Detail = Record<string, unknown>;

const at = (from: unknown, ...path: string[]): unknown =>
    path.reduce<unknown>(
        (value, key) => (value && typeof value === 'object' ? (value as Detail)[key] : undefined),
        from,
    );

const word = (from: unknown, ...path: string[]): string => {
    const found = at(from, ...path);
    return typeof found === 'string' ? found : typeof found === 'number' ? String(found) : '';
};

const dollars = (cents: unknown) =>
    typeof cents === 'number' ? `$${(cents / 100).toLocaleString('en-US', { minimumFractionDigits: 0 })}` : 'no limit';

const services: Record<string, string> = {
    github: 'GitHub',
    gitlab: 'GitLab',
    linear: 'Linear',
    own_system: 'their own system',
    azure_devops: 'Azure DevOps',
    jira: 'Jira',
    bitbucket: 'Bitbucket',
    sentry: 'Sentry',
    pagerduty: 'PagerDuty',
    datadog: 'Datadog',
};
const service = (key: string) => (key === 'own_system' && systemName()) || (services[key] ?? key);

/** What changed in a project's settings, in a few words. */
const parts: Record<string, string> = {
    name: 'its name',
    default_branch: 'the branch runs start from',
    image: 'the image it runs in',
    account: 'the account its code goes through',
    sentry: 'what it hears from Sentry',
    pagerduty: 'what it hears from PagerDuty',
    datadog: 'what it hears from Datadog',
};

const ways: Record<string, string> = {
    password: 'with a password',
    password_and_code: 'with a password and a code',
    single_sign_on: 'through the identity provider',
    microsoft: 'with Microsoft',
    github: 'with GitHub',
};

/** Which open security points somebody approved a change with. */
function lookedAt(detail: unknown): string | undefined {
    const keys = at(detail, 'security', 'looked_at');
    if (!Array.isArray(keys) || keys.length === 0) return undefined;
    if (keys.includes(NOT_CHECKED))
        return 'Nobody could check its security, so they went through the points themselves';
    return keys.length === 1
        ? 'They looked at the security point that was open'
        : `They looked at the ${keys.length} security points that were open`;
}

/** Every kind of entry in words. One Tollgate starts writing later shows by its own name. */
export function says(entry: Entry): Said {
    const { kind, detail, by } = entry;
    const person = word(detail, 'person', 'name') || word(detail, 'person', 'email') || 'someone';
    const themselves = by !== null && by.id === at(detail, 'person', 'id');
    const role = word(detail, 'role') as Role;
    const as = role in roleNames ? ` as ${aRole(role)}` : '';
    const run = entry.run ? `/runs/${entry.run}` : undefined;
    const rules = word(detail, 'rule_set', 'name');
    const version = word(detail, 'version', 'number');
    const route = word(detail, 'route', 'name');
    const people = { href: '/people' };
    const door = word(detail, 'how');
    const theirs = doorNames[door as Door] ?? 'a company account';
    const setup = { href: door in doorNames ? `/people/${door}` : '/people' };
    switch (kind) {
        case 'run.submitted':
            return { icon: 'runs', text: 'started a run', href: run };
        case 'team.started':
            return { icon: 'team', text: 'agreed to a team’s plan', tone: 'yes', href: run };
        case 'approval.recorded':
            return {
                icon: 'check',
                text: 'approved a change, which needs one more approval',
                more: lookedAt(detail),
                tone: 'yes',
                href: run,
            };
        case 'approved':
            return { icon: 'check', text: 'approved a change', more: lookedAt(detail), tone: 'yes', href: run };
        case 'declined':
            return { icon: 'blocked', text: 'declined a change', more: word(detail, 'reason'), tone: 'no', href: run };
        case 'sent_back':
            return {
                icon: 'reverted',
                text: 'sent a change back',
                more: word(detail, 'notes'),
                tone: 'no',
                href: run,
            };
        case 'stopped':
            return { icon: 'stop', text: 'stopped a run', tone: 'no', href: run };
        case 'delivered':
            return { icon: 'merged', text: 'delivered the approved change', tone: 'yes', href: run };
        case 'marked_tickets.on':
            return {
                icon: 'ticket',
                text: `lets marked tickets in ${service(word(detail, 'provider'))} start runs`,
                href: '/autopilot',
            };
        case 'backup.went_on':
            return {
                icon: 'exports',
                text: 'let Tollgate go on after it was put back from a backup',
                tone: 'yes',
                href: '/dashboard',
            };
        case 'marked_tickets.off':
            return { icon: 'ticket', text: 'stopped marked tickets from starting runs', href: '/autopilot' };
        case 'wish.started': {
            const tasks = Number(at(detail, 'tasks'));
            return {
                icon: 'wish',
                text: `said yes to the plan for a wish, which starts ${tasks === 1 ? 'its task' : `its ${tasks} tasks in order`}`,
                tone: 'yes',
                href: `/wishes/${word(detail, 'wish')}`,
            };
        }
        case 'lesson.kept':
            return { icon: 'lessons', text: 'kept a lesson for the next agents', tone: 'yes', href: '/lessons' };
        case 'lesson.written':
            return { icon: 'lessons', text: 'wrote a lesson for the next agents', tone: 'yes', href: '/lessons' };
        case 'lesson.dismissed':
            return { icon: 'lessons', text: 'turned a lesson down', tone: 'no', href: '/lessons' };
        case 'lesson.retired':
            return { icon: 'lessons', text: 'retired a lesson', href: '/lessons' };
        case 'rule_version.proposed':
            return {
                icon: 'edit',
                text: `proposed version ${version} of ${rules}`,
                href: `/rule-versions/${word(detail, 'version', 'id')}`,
            };
        case 'rule_version.approved':
            return {
                icon: 'rules',
                text: `approved version ${version} of ${rules}`,
                more: at(detail, 'self_approved') ? 'Their own proposal, since they worked alone' : undefined,
                tone: 'yes',
                href: `/rule-versions/${word(detail, 'version', 'id')}`,
            };
        case 'policy_repository.linked':
            return { icon: 'branch', text: `linked the rules to ${word(detail, 'repo')}`, href: '/rule-sets' };
        case 'policy_repository.unlinked':
            return { icon: 'branch', text: 'unlinked the rules from their repository', href: '/rule-sets' };
        case 'policy_repository.account':
            return {
                icon: 'branch',
                text: `had the rules’ repository read through ${word(detail, 'after') || 'no account'}`,
                href: '/rule-sets',
            };
        case 'person.invited':
            return { icon: 'mail', text: `asked ${person} in${as}`, ...people };
        case 'person.role_asked':
            return { icon: 'people', text: `asked to have ${person}${as}`, ...people };
        case 'person.approved':
            return { icon: 'check', text: `agreed to ${person}${as}`, tone: 'yes', ...people };
        case 'person.declined':
            return { icon: 'blocked', text: `turned down ${person}${as}`, tone: 'no', ...people };
        case 'person.withdrawn':
            return { icon: 'reverted', text: `took back what was asked for ${person}`, ...people };
        case 'person.code_made':
            return { icon: 'key', text: `made a new code for ${person}`, ...people };
        case 'person.link_made':
            return { icon: 'chain', text: `made a link for ${person}`, ...people };
        case 'person.arrived':
            return {
                icon: 'people',
                text: `asks for a role for ${person}, who signed in with ${theirs}`,
                more: detail.guest === true ? 'Their account belongs to another company' : undefined,
                ...people,
            };
        case 'person.turned_away':
            return { icon: 'blocked', text: `turned ${person} away`, tone: 'no', ...people };
        case 'person.connected':
            return { icon: 'key', text: `signs in with ${theirs} from now on, as ${word(detail, 'as')}`, ...people };
        case 'sign_in.set_up':
            return { icon: 'key', text: `set up signing in with ${theirs} for ${word(detail, 'named')}`, ...setup };
        case 'sign_in.tried':
            return { icon: 'key', text: `tried signing in with ${theirs}. It waits for a second person`, ...people };
        case 'sign_in.works':
            return {
                icon: 'check',
                text: `turned on signing in with ${theirs} for ${word(detail, 'named')}`,
                tone: 'yes',
                ...setup,
            };
        case 'sign_in.declined':
            return { icon: 'blocked', text: `turned down an app for signing in with ${theirs}`, tone: 'no', ...setup };
        case 'sign_in.turned_off':
            return { icon: 'unplug', text: `turned off signing in with ${theirs}`, tone: 'no', ...setup };
        case 'person.joined':
            return themselves
                ? { icon: 'connected', text: `joined${as}`, ...people }
                : { icon: 'connected', text: `let ${person} in${as}`, ...people };
        case 'person.role_changed': {
            const from = word(detail, 'from') as Role;
            const to = word(detail, 'to') as Role;
            return {
                icon: 'people',
                text: `made ${themselves ? 'themself' : person} ${to in roleNames ? aRole(to) : to}`,
                more: from in roleNames ? `Before: ${roleNames[from].toLowerCase()}` : undefined,
                ...people,
            };
        }
        case 'person.removed':
            return themselves
                ? { icon: 'logout', text: 'left', tone: 'no', ...people }
                : { icon: 'logout', text: `removed ${person}`, tone: 'no', ...people };
        case 'person.signed_in':
            return { icon: 'key', text: `signed in ${ways[word(detail, 'how')] ?? ''}`.trim(), ...people };
        case 'organization.one_person':
            return { icon: 'people', text: 'said one person works here alone again', ...people };
        case 'token.created':
            return {
                icon: 'key',
                text: `made the API token ${word(detail, 'token', 'name')}${themselves ? '' : ` for ${person}`}`,
                ...people,
            };
        case 'token.cancelled':
            return {
                icon: 'key',
                text: `cancelled ${themselves ? 'their' : `${person}’s`} API token ${word(detail, 'token', 'name')}`,
                tone: 'no',
                ...people,
            };
        case 'project.added':
            return { icon: 'folder', text: 'added the project', href: '/projects' };
        case 'project.removed':
            return { icon: 'trash', text: 'removed the project', tone: 'no', href: '/projects' };
        case 'project.restored':
            return { icon: 'folder', text: 'brought the project back', href: '/projects' };
        case 'project.people': {
            const seen = at(detail, 'people');
            const names = Array.isArray(seen) ? seen.map((one) => word(one, 'name')).join(', ') : '';
            return at(detail, 'limited')
                ? {
                      icon: 'lock',
                      text: 'said only some people see the project',
                      more: names || 'Nobody is named, so only roles that see every project do',
                      href: '/projects',
                  }
                : { icon: 'people', text: 'let everyone see the project', href: '/projects' };
        }
        case 'project.changed': {
            const before = at(detail, 'from') ?? at(detail, 'before');
            const after = at(detail, 'to') ?? at(detail, 'after');
            const changed = Object.keys(parts).filter(
                (key) => JSON.stringify(at(before, key)) !== JSON.stringify(at(after, key)),
            );
            return {
                icon: 'edit',
                text: `changed ${changed.map((key) => parts[key]).join(' and ') || 'the project'}`,
                href: '/projects',
            };
        }
        case 'integration.connected':
            return {
                icon: 'integrations',
                text: `connected ${service(word(detail, 'integration', 'provider'))}`,
                href: '/integrations',
            };
        case 'integration.disconnected':
            return {
                icon: 'unplug',
                text: `disconnected ${service(word(detail, 'integration', 'provider'))}`,
                tone: 'no',
                href: '/integrations',
            };
        case 'model_route.saved':
            return {
                icon: 'models',
                text: at(detail, 'before') ? `changed the model ${route}` : `added the model ${route}`,
                more: hostOf(word(detail, 'after', 'base_url')),
                href: '/routes',
            };
        case 'model_route.asked':
            return {
                icon: 'models',
                text: `asked for the model ${route}`,
                more: hostOf(word(detail, 'after', 'base_url')),
                href: '/routes',
            };
        case 'model_route.declined':
            return { icon: 'models', text: `turned down the model ${route}`, tone: 'no', href: '/routes' };
        case 'model_route.removed':
            return { icon: 'models', text: `removed the model ${route}`, tone: 'no', href: '/routes' };
        case 'budget.changed':
            return {
                icon: 'cost',
                text: `set the monthly budget to ${dollars(at(detail, 'to'))}`,
                more: `Before: ${dollars(at(detail, 'from'))}`,
                href: '/routes',
            };
        case 'backup.restored':
            return {
                icon: 'exports',
                text: 'was put back from a backup',
                more: `Made ${word(detail, 'made_at').slice(0, 16).replace('T', ' at ')} UTC. What happened after that is undone.`,
                tone: 'no',
                href: '/exports',
            };
        case 'export.added':
            return {
                icon: 'exports',
                text: `sends records to ${word(detail, 'destination', 'name')}`,
                href: '/exports',
            };
        case 'export.removed':
            return {
                icon: 'exports',
                text: `stopped sending records to ${word(detail, 'destination', 'name')}`,
                tone: 'no',
                href: '/exports',
            };
        case 'retention.changed':
            return {
                icon: 'clock',
                text: at(detail, 'to')
                    ? `set records to be kept for ${word(detail, 'to')} days`
                    : 'stopped asking for records to be kept',
                href: '/exports',
            };
        default:
            return { icon: 'activity', text: kind.replace(/[._]/g, ' ') };
    }
}

function hostOf(address: string): string | undefined {
    try {
        return new URL(address).host;
    } catch {
        return undefined;
    }
}

/** The day of a moment, in words where it is close. */
export function dayOf(moment: string, now: Date): string {
    const then = new Date(moment);
    const start = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
    const days = Math.round((start(now) - start(then)) / 86_400_000);
    if (days === 0) return 'Today';
    if (days === 1) return 'Yesterday';
    return then.toLocaleDateString([], {
        weekday: 'long',
        day: 'numeric',
        month: 'long',
        ...(then.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
    });
}

/** Entries that stand under one day, in the order they came. */
export function byDay(entries: Entry[], now: Date): { day: string; entries: Entry[] }[] {
    const days: { day: string; entries: Entry[] }[] = [];
    for (const entry of entries) {
        const day = dayOf(entry.at, now);
        if (days.at(-1)?.day === day) days.at(-1)!.entries.push(entry);
        else days.push({ day, entries: [entry] });
    }
    return days;
}
