import type { Blocked, ImprovementKind, Project } from '../../types';

/** A service that knows what goes wrong in production. */
export type Source = 'sentry' | 'pagerduty' | 'datadog';

/** What the rules say about the proposals one service leads to. */
export interface Asked {
    /** Whether someone could write one now, could once a version is approved, or couldn't. */
    state: 'open' | 'waits' | 'closed' | 'unread' | 'silent';
    /** The version that waits for approval and would change that. */
    version: { id: number; number: number } | null;
    /** The kinds no rules ask for. */
    missing: ImprovementKind[];
    /** Those they ask for although nobody could write them. */
    blocked: Blocked[];
}

/** What a project hears from at one service, and how far that is from a proposal. */
export interface Heard {
    source: Source;
    connected: boolean;
    /** Why the connection stopped, if it did. */
    problem: string | null;
    /** What the service knows it by, such as a project's slug at Sentry. */
    place: string | null;
    /** What people call it, where its ID says nothing to them. */
    called: string | null;
    rules: Asked;
    /** The proposals from there that wait for a person. */
    waiting: number;
}

export interface Hears {
    sources: Heard[];
    /** The rules where this person can ask for proposals, if they may. */
    rule_set: number | null;
    /** When Tollgate last looked, what it read then, and where something couldn't be read. */
    looked: { at: string; read: Source[]; unread: Source[] } | null;
}

export interface Place {
    id: string;
    name: string;
}

/** What a service lists for a project to hear from. */
export interface Listed {
    source: Source | null;
    places: Place[];
    /** Why it lists nothing. */
    problem: string | null;
}

interface HeardAt {
    /** What it calls the thing a project hears from. */
    place: string;
    /** Whether an ID there is a code that says nothing to people. */
    coded?: true;
    which: (project: string) => string;
    /** What Tollgate proposes from there. */
    leads: string;
}

export const heardAt: Record<Source, HeardAt> = {
    sentry: {
        place: 'Sentry project',
        which: (project) => `Which Sentry project is ${project}?`,
        leads: 'A regression test for each error someone marks as resolved there.',
    },
    pagerduty: {
        place: 'service',
        coded: true,
        which: (project) => `Which PagerDuty service is ${project}?`,
        leads: 'An alert for each incident a person had to report, and a runbook for each one monitoring raised.',
    },
    datadog: {
        place: 'tag',
        which: (project) => `Which tag do the Datadog monitors of ${project} carry?`,
        leads: 'A runbook for each monitor that fired and recovered.',
    },
};

export const isSource = (value: unknown): value is Source => typeof value === 'string' && Object.hasOwn(heardAt, value);

const said = { open: 'listens', waits: 'approve', closed: 'clear', unread: 'mend', silent: 'ask' } as const;

export type Step = 'connect' | 'reconnect' | 'choose' | (typeof said)[Asked['state']];

/** The one thing to do next before someone can start a proposal from there. */
export function nextStep({ connected, problem, place, rules }: Heard): Step {
    if (!connected) return 'connect';
    if (problem) return 'reconnect';
    return place === null ? 'choose' : said[rules.state];
}

const plain = (text: string) => text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '');

/** Whether a place is called like the project or its repository, and so is most likely its own. */
export function isNamesake(place: Place, project: Pick<Project, 'name' | 'repo'>): boolean {
    const names = [project.name, project.repo.split('/').at(-1) ?? ''].map(plain);
    // Datadog's tags say what they name first, as in `service:api`.
    const called = [place.id.split(':').at(-1) ?? '', place.name].map(plain);
    return called.some((name) => name !== '' && names.includes(name));
}

/** What is said of a place under its name: its ID, where that tells more than the name. */
export function told({ id, name }: Place, places: Place[], source: Source): string | null {
    const alone = places.filter((place) => place.name === name).length === 1;
    return alone && (heardAt[source].coded || plain(id) === plain(name)) ? null : id;
}

/** The places that hold every word of `text`, those called like the project first. */
export function found(places: Place[], text: string, project: Pick<Project, 'name' | 'repo'>): Place[] {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean);
    const rank = (place: Place) => (isNamesake(place, project) ? 0 : 1);
    return places
        .filter(({ id, name }) => words.every((word) => `${id} ${name}`.toLowerCase().includes(word)))
        .toSorted((a, b) => rank(a) - rank(b));
}
