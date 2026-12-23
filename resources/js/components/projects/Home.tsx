import { Link } from '@inertiajs/react';
import { useState } from 'react';

import type { ListedProject, RuleLevel, RunStatus } from '../../types';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { hostNames } from '../map/LoopScene';
import { Dot } from '../overview';
import { ago, groupOf, groups } from '../progress';
import { ProjectMark } from './Mark';
import { about, useChoice, waits } from './choice';

interface Related {
    id: number;
    name: string;
    how: string | null;
}

/** What a project's own dashboard says about it before its work. */
export interface HomeData {
    id: number;
    name: string;
    code_host: ListedProject['code_host'];
    repo: string;
    default_branch: string;
    team: string | null;
    uses: Related[];
    used_by: Related[];
    rules: { id: number; name: string; level: RuleLevel; version: number }[];
    /** How many lessons its agents are told, unless the rules turn them off. */
    lessons: number | null;
    may_change: boolean;
}

/** One project on the dashboard of all of them. */
export interface OverviewCard {
    id: number;
    running: number;
    last: { id: number; title: string; status: RunStatus; at: string } | null;
}

/** Where the chosen project is, which projects it works with, and the rules that hold for it. */
export function ProjectHome({ home }: { home: HomeData }) {
    return (
        <section
            aria-label={`About ${home.name}`}
            className="mb-6 grid gap-x-8 gap-y-5 rounded-2xl border border-rule bg-white p-5 shadow-sm @3xl:grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)]"
        >
            <div className="min-w-0">
                <h2 className="mb-2.5 text-sm font-medium">Works with</h2>
                {home.uses.length + home.used_by.length > 0 ? (
                    <Neighbors home={home} />
                ) : (
                    <p className="text-sm text-muted">
                        No other project so far.{' '}
                        {home.may_change && (
                            <Link href="/projects" className="text-sign underline-offset-2 hover:underline">
                                Link one it uses
                            </Link>
                        )}
                    </p>
                )}
            </div>
            <div className="min-w-0">
                <h2 className="mb-2.5 text-sm font-medium">Rules that hold here</h2>
                {home.rules.length > 0 ? (
                    <ul className="flex flex-wrap gap-2 text-sm">
                        {home.rules.map((rule) => (
                            <li key={rule.id} className="min-w-0">
                                <Link
                                    href={`/rule-sets/${rule.id}`}
                                    title={levels[rule.level]}
                                    className="flex min-h-9 min-w-0 items-center gap-1.5 rounded-lg border border-rule px-2.5 hover:border-sign hover:text-sign"
                                >
                                    <Icon
                                        name={rule.level === 'repo' ? 'folder' : 'rules'}
                                        className="size-4 shrink-0"
                                    />
                                    <span className="truncate">{rule.name}</span>
                                    <span className="text-xs text-muted">v{rule.version}</span>
                                </Link>
                            </li>
                        ))}
                    </ul>
                ) : (
                    <p className="text-sm text-muted">None are in force, so nothing can start here.</p>
                )}
                {home.lessons !== null && (
                    <Link
                        href={about('/lessons', home.id)}
                        className="mt-3 flex items-center gap-1.5 text-sm text-muted hover:text-sign"
                    >
                        <Icon name="lessons" className="size-4 shrink-0" />
                        {home.lessons === 0
                            ? 'No lessons from earlier runs yet'
                            : `Agents start with ${home.lessons === 1 ? '1 lesson' : `${home.lessons} lessons`}`}
                    </Link>
                )}
            </div>
        </section>
    );
}

const levels: Record<RuleLevel, string> = {
    org: 'For every project',
    team: 'For the team’s projects',
    repo: 'For this project alone',
};

/** The project in the middle, what it uses on its left and what uses it on its right. */
function Neighbors({ home }: { home: HomeData }) {
    return (
        <div className="flex flex-col gap-2 @xl:flex-row @xl:items-center">
            {home.uses.length > 0 && <Side projects={home.uses} />}
            {home.uses.length > 0 && <Uses />}
            <span className="flex h-11 min-w-0 shrink-0 items-center gap-2 self-start rounded-xl border-2 border-sign bg-tint/50 px-3 text-sm font-medium @xl:self-center">
                <ProjectMark id={home.id} />
                <span className="truncate">{home.name}</span>
            </span>
            {home.used_by.length > 0 && <Uses />}
            {home.used_by.length > 0 && <Side projects={home.used_by} />}
        </div>
    );
}

/** What stands before it is used by what stands after it. */
function Uses() {
    return (
        <span className="flex shrink-0 items-center gap-1 pl-3 text-xs text-muted @xl:flex-col @xl:pl-0">
            used by
            <Icon name="arrow" className="size-4 rotate-90 text-live @xl:rotate-0" />
        </span>
    );
}

function Side({ projects }: { projects: Related[] }) {
    return (
        <ul className="flex min-w-0 flex-col gap-2">
            {projects.map((project) => (
                <li key={project.id} className="min-w-0">
                    <Link
                        href={about('/dashboard', project.id)}
                        className="flex min-h-11 min-w-0 items-center gap-2 rounded-xl border border-rule px-3 py-1.5 text-sm hover:border-sign hover:text-sign"
                    >
                        <ProjectMark id={project.id} />
                        <span className="min-w-0">
                            <span className="block truncate font-medium">{project.name}</span>
                            {project.how && <span className="block text-xs text-muted">{project.how}</span>}
                        </span>
                    </Link>
                </li>
            ))}
        </ul>
    );
}

/** The chosen project's name with where its code is, in place of the greeting. */
export function ProjectHeading({ home }: { home: HomeData }) {
    return (
        <div className="flex min-w-0 items-center gap-3">
            <ProjectMark id={home.id} size="large" />
            <div className="min-w-0">
                <h1 className="text-2xl font-semibold break-words">{home.name}</h1>
                <p className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted">
                    <span className="flex min-w-0 items-center gap-1.5" title={home.repo}>
                        {home.code_host === 'local' ? (
                            <Icon name="folder" className="size-4 shrink-0" />
                        ) : (
                            <Logo service={home.code_host} name={hostNames[home.code_host]} bare size="size-4" />
                        )}
                        <span className="truncate">{home.repo.split('/').slice(-2).join('/')}</span>
                    </span>
                    <span className="flex items-center gap-1">
                        <Icon name="branch" className="size-4" />
                        {home.default_branch}
                    </span>
                    {home.team && (
                        <span className="flex items-center gap-1">
                            <Icon name="people" className="size-4" />
                            {home.team}
                        </span>
                    )}
                    {home.may_change && (
                        <Link
                            href={`/projects/${home.id}/edit`}
                            className="text-sign underline-offset-2 hover:underline"
                        >
                            Settings
                        </Link>
                    )}
                </p>
            </div>
        </div>
    );
}

/** How many cards show before the rest is asked for. */
const FIRST = 6;

/** A card for each project, the one that needs this person first. */
export function Overview({ cards }: { cards: OverviewCard[] }) {
    const { find } = useChoice();
    const [all, setAll] = useState(false);
    if (cards.length === 0) return null;
    const shown = all ? cards : cards.slice(0, FIRST);
    return (
        <section aria-label="Your projects" className="mb-6">
            <ul className="grid gap-3 @lg:grid-cols-2 @4xl:grid-cols-3">
                {shown.map((card) => {
                    const project = find(card.id);
                    const group = card.last && groups.find((one) => one.key === groupOf[card.last!.status]);
                    return (
                        <li key={card.id} className="min-w-0">
                            <Link
                                href={about('/dashboard', card.id)}
                                className={`flex h-full flex-col gap-3 rounded-2xl border bg-white p-4 shadow-sm transition hover:border-sign hover:shadow ${
                                    project?.waiting ? 'border-amber' : 'border-rule'
                                }`}
                            >
                                <span className="flex min-w-0 items-center gap-2.5">
                                    <ProjectMark id={card.id} size="medium" />
                                    <span className="min-w-0 flex-1 truncate font-semibold">{project?.name}</span>
                                    {card.running > 0 && (
                                        <span className="flex shrink-0 items-center gap-1.5 rounded-full bg-live/15 px-2.5 py-0.5 text-xs font-medium text-live-deep">
                                            <Dot color="bg-live" pulse size="size-2" />
                                            {card.running} running
                                        </span>
                                    )}
                                    {project && project.waiting > 0 && (
                                        <span className="shrink-0 rounded-full bg-amber px-2.5 py-0.5 text-xs font-semibold">
                                            {waits([project])} for you
                                        </span>
                                    )}
                                </span>
                                <span className="flex min-w-0 items-center gap-2 text-sm text-muted">
                                    {card.last && group ? (
                                        <>
                                            <Dot color={group.dot} size="size-2" />
                                            <span className="min-w-0 flex-1 truncate">
                                                <span className="sr-only">{group.label}: </span>
                                                {card.last.title}
                                            </span>
                                            <span className="shrink-0 text-xs">{ago(card.last.at)}</span>
                                        </>
                                    ) : (
                                        'No runs yet'
                                    )}
                                </span>
                            </Link>
                        </li>
                    );
                })}
            </ul>
            {cards.length > FIRST && (
                <button
                    type="button"
                    onClick={() => setAll(!all)}
                    className="mt-3 text-sm font-medium text-sign underline-offset-2 hover:underline"
                >
                    {all ? 'Show fewer' : `Show all ${cards.length} projects`}
                </button>
            )}
        </section>
    );
}
