import { router, usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import type { ListedProject, ProjectChoice, SharedProps } from '../../types';
import { type Mark, marksOf } from './marks';

/** The pages that show one project's things when one is chosen. */
const FOLLOWING = [
    '/dashboard',
    '/wishes',
    '/runs',
    '/improvements',
    '/lessons',
    '/harness',
    '/structure',
    '/security',
    '/autopilot',
    '/rule-sets',
    '/metrics',
    '/activity',
];

/** The pages that are the same whichever project is chosen. */
const SHARED = ['/projects', '/people', '/routes', '/integrations', '/notifications', '/exports', '/accounts', '/you'];

const pathOf = (url: string) => url.split(/[?#]/)[0];

/** Whether the page at `url` lists only the chosen project's things. */
export const follows = (url: string) => FOLLOWING.includes(pathOf(url));

/** Whether the page at `url` is the same for every project. */
export const isShared = (url: string) => SHARED.includes(pathOf(url));

/** `href` about the project `id`, or about all of them. */
export function about(href: string, id: number | 'all' | null): string {
    if (id === null) return href;
    const [path, query] = href.split('?');
    const asked = new URLSearchParams(query);
    asked.set('project', String(id));
    return `${path}?${asked}`;
}

/** Where choosing another project leads from the page at `url`: the list it is on or belongs to. */
export function landing(url: string): string {
    const path = pathOf(url);
    if (path === '/runs/create' || follows(url) || isShared(url)) {
        // The rest of a list's own address, such as which runs it shows, holds for the next project too.
        const asked = new URLSearchParams(url.split('?')[1]);
        const kept = ['show', 'days', 'about'].flatMap((key) => (asked.has(key) ? [[key, asked.get(key)!]] : []));
        const query = new URLSearchParams(kept).toString();
        return query ? `${path}?${query}` : path;
    }
    const list = FOLLOWING.find((page) => path.startsWith(`${page}/`));
    if (list) return list;
    return path.startsWith('/rule-') ? '/rule-sets' : '/dashboard';
}

export interface Chosen {
    id: number | null;
    missing: boolean;
    /** The projects to choose from. */
    projects: ListedProject[];
    project: ListedProject | undefined;
    find: (id: number) => ListedProject | undefined;
    mark: (id: number) => Mark | undefined;
    /** `href` with the choice in it, for a link to a page that follows it. */
    to: (href: string) => string;
}

function read(choice: ProjectChoice): Chosen {
    const { id, missing, projects } = choice;
    const marks = marksOf(projects);
    const find = (wanted: number) => projects.find((project) => project.id === wanted);
    return {
        id,
        missing,
        projects: projects.filter((project) => !project.removed),
        project: id === null ? undefined : find(id),
        find,
        mark: (wanted) => marks.get(wanted),
        to: (href) => (follows(href) ? about(href, id) : href),
    };
}

/** What was worked out from each answer of the server: a long list asks for it in every line. */
const known = new WeakMap<ProjectChoice, Chosen>();
const none: ProjectChoice = { id: null, missing: false, projects: [] };

export function useChoice(): Chosen {
    // An error page may come without it.
    const choice = usePage<Partial<SharedProps>>().props.choice ?? none;
    const chosen = known.get(choice) ?? read(choice);
    known.set(choice, chosen);
    return chosen;
}

/** Keeps the choice in the address of a page that follows it, so its link and its refreshes stay on it. */
export function useChoiceInAddress() {
    const { url } = usePage();
    const { id } = useChoice();
    useEffect(() => {
        if (id === null || !follows(url) || new URLSearchParams(url.split('?')[1]).has('project')) return;
        router.replace({ url: about(url, id), preserveState: true, preserveScroll: true });
    }, [id, url]);
}

const PINNED = 'tollgate.pinned';

export function pinned(): number[] {
    try {
        const kept: unknown = JSON.parse(localStorage.getItem(PINNED) ?? '[]');
        return Array.isArray(kept) ? kept.filter((id): id is number => typeof id === 'number') : [];
    } catch {
        return [];
    }
}

/** Pins the project `id`, or lets it go. Returns those pinned now. */
export function pin(id: number): number[] {
    const now = pinned();
    const next = now.includes(id) ? now.filter((one) => one !== id) : [...now, id];
    try {
        localStorage.setItem(PINNED, JSON.stringify(next));
    } catch {
        // A browser that keeps nothing shows them in their usual order.
    }
    return next;
}

/** How much waits in `projects`, with a plus when there is more than was looked at. */
export function waits(projects: ListedProject[]): string {
    const sum = projects.reduce((all, project) => all + project.waiting, 0);
    return projects.some((project) => project.more) ? `${sum}+` : String(sum);
}

/** The projects `text` finds, pinned ones first and then those where something waits. */
export function offered(projects: ListedProject[], text: string, pins: number[]): ListedProject[] {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean);
    const several = new Set(projects.map((project) => project.organization_id)).size > 1;
    const found = projects.filter((project) => {
        const said = [project.name, project.team, several && project.organization].join(' ').toLowerCase();
        return words.every((word) => said.includes(word));
    });
    const rank = (project: ListedProject) => [
        pins.includes(project.id) ? 0 : 1,
        project.waiting > 0 ? 0 : 1,
        project.running > 0 ? 0 : 1,
    ];
    return found.sort((a, b) => {
        const [mine, other] = [rank(a), rank(b)];
        const differs = mine.findIndex((value, index) => value !== other[index]);
        return differs === -1 ? a.name.localeCompare(b.name) : mine[differs] - other[differs];
    });
}
