import { Form, Link } from '@inertiajs/react';
import { useState } from 'react';

import type { Project } from '../../types';
import CommandBox from '../CommandBox';
import { Text } from '../changes/Text';
import { Icon } from '../icons';
import { ago } from '../progress';
import { ProjectMark, ProjectName } from '../projects/Mark';
import { about, useChoice } from '../projects/choice';
import { Decided, SuggestionCard } from '../structure/Suggestions';
import type { Suggestion } from '../structure/types';
import { TopicCard } from './Points';
import { type Topic, points, topicIcon } from './types';

/** How a project stands, from the last check-up of each list. */
export interface Checkup {
    project_id: number;
    by: string | null;
    at: string | null;
    commit: string | null;
    summary: string;
    met: number;
    open: number;
    not_relevant: number;
    unanswered: number;
}

export interface CheckedOwner {
    id: number;
    name: string;
    projects: Project[];
    /** The projects whose rules let a person's own Claude Code read them. */
    readable: number[];
    /** The projects whose rules name an agent that reads them in the sandbox. */
    sandboxed: number[];
    checkups: Checkup[];
    suggestions: Suggestion[];
    /** This person's check-up under way: a run in the sandbox, or a command they run themself. */
    waiting: {
        id: number;
        projects: number[];
        topics: string[];
        run: number | null;
        command: string | null;
        refusal: string | null;
    } | null;
    /** Why this person's last check-up came to nothing. */
    failed: string | null;
    may_check: boolean;
}

/** Every point of one project, list by list. */
export interface Whole {
    project_id: number;
    topics: (Topic & { at: string | null })[];
}

export function Checkups({
    owner,
    lists,
    whole,
    named,
}: {
    owner: CheckedOwner;
    lists: Topic[];
    whole: Whole | null;
    named: boolean;
}) {
    const { projects, checkups, suggestions, may_check: mayCheck } = owner;
    const open = suggestions.filter((one) => one.state === 'open');
    const decided = suggestions.filter((one) => one.state !== 'open');
    const mine = whole && projects.some((project) => project.id === whole.project_id) ? whole : null;
    return (
        <section className="mb-10 space-y-8" aria-label={`Check-ups of ${owner.name}`}>
            {named && <h2 className="text-lg font-medium">{owner.name}</h2>}
            {mayCheck && <Ask owner={owner} lists={lists} />}
            {checkups.length > 0 && (
                <div>
                    <h2 className="mb-3 text-lg font-medium">How your projects stand</h2>
                    <ul className="grid gap-3 md:grid-cols-2">
                        {checkups.map((checkup) => (
                            <Standing key={checkup.project_id} checkup={checkup} projects={projects} />
                        ))}
                    </ul>
                </div>
            )}
            {checkups.length > 0 && (
                <div>
                    <h2 className="mb-1 text-lg font-medium">
                        To fix <span className="text-muted">{open.length}</span>
                    </h2>
                    <p className="mb-3 text-sm text-muted">
                        {open.length > 0
                            ? 'The most serious first. Each starts a run of its own, and you approve its change as any other.'
                            : 'Nothing is open. Check again after your project has changed.'}
                    </p>
                    <ul className="space-y-3">
                        {open.map((one) => (
                            <SuggestionCard
                                key={one.id}
                                suggestion={one}
                                project={projects.find((project) => project.id === one.project_id)}
                                mayDecide={mayCheck}
                            />
                        ))}
                    </ul>
                </div>
            )}
            {mine && (
                <div>
                    <h2 className="mb-3 text-lg font-medium">Point by point</h2>
                    <div className="grid items-start gap-3 md:grid-cols-2">
                        {mine.topics.map((topic) => (
                            <TopicCard
                                key={topic.key}
                                topic={topic}
                                says={topic.at && `Checked ${ago(topic.at)}`}
                                folded
                            />
                        ))}
                    </div>
                </div>
            )}
            {decided.length > 0 && (
                <div>
                    <h2 className="mb-1 text-lg font-medium">Decided</h2>
                    <p className="mb-3 text-sm text-muted">Each new check-up is told these.</p>
                    <Decided suggestions={decided} projects={projects} />
                </div>
            )}
        </section>
    );
}

const bars = [
    { key: 'open', says: 'open', look: 'bg-stop' },
    { key: 'unanswered', says: 'not answered', look: 'bg-amber' },
    { key: 'met', says: 'met', look: 'bg-sign' },
    { key: 'not_relevant', says: 'not about this project', look: 'bg-rule' },
] as const;

function Standing({ checkup, projects }: { checkup: Checkup; projects: Project[] }) {
    const { id: chosen } = useChoice();
    const shown = bars.filter(({ key }) => checkup[key] > 0);
    return (
        <li className="rounded-xl border border-rule bg-white p-4 shadow-sm">
            <div className="flex items-center justify-between gap-3">
                <ProjectName
                    id={checkup.project_id}
                    name={projects.find((project) => project.id === checkup.project_id)?.name}
                />
                <span
                    className={`shrink-0 rounded-full px-2.5 py-0.5 text-xs font-medium ${checkup.open > 0 ? 'bg-stop/10 text-stop' : 'bg-good/60'}`}
                >
                    {checkup.open > 0 ? `${checkup.open} open` : 'Nothing open'}
                </span>
            </div>
            <div className="mt-3 flex h-2.5 gap-0.5 overflow-hidden rounded-full" aria-hidden="true">
                {shown.map(({ key, look }) => (
                    <span key={key} className={look} style={{ flexGrow: checkup[key] }} />
                ))}
            </div>
            <ul className="mt-2 flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted">
                {shown.map(({ key, says, look }) => (
                    <li key={key} className="flex items-center gap-1.5 tabular-nums">
                        <span aria-hidden="true" className={`size-2 rounded-full ${look}`} />
                        {checkup[key]} {says}
                    </li>
                ))}
            </ul>
            <p className="mt-3 text-sm break-words">
                <Text text={checkup.summary} />
            </p>
            <p className="mt-2 text-xs text-muted">
                {checkup.at && `Checked ${ago(checkup.at)}`}
                {checkup.by && ` for ${checkup.by}`}. An agent can be wrong, so this is no security test.
            </p>
            {chosen === null && projects.length > 1 && (
                <Link
                    href={about('/security', checkup.project_id)}
                    className="mt-2 inline-block text-sm text-sign hover:underline"
                >
                    See every point
                </Link>
            )}
        </li>
    );
}

const PLACES = {
    sandbox: {
        label: 'Tollgate’s sandbox',
        note: 'The agent your rules name reads it. It counts toward the budget.',
    },
    own_computer: { label: 'My computer', note: 'Uses some of your Claude plan.' },
};
type PlaceName = keyof typeof PLACES;

const pill = (on: boolean) =>
    `flex min-h-10 items-center gap-2 rounded-lg border px-3 text-sm ${
        on ? 'border-sign bg-tint font-medium text-sign' : 'border-rule bg-white hover:bg-paper'
    }`;

/** Asks for a check-up of one project, and shows how the one under way is done. */
function Ask({ owner, lists }: { owner: CheckedOwner; lists: Topic[] }) {
    const { projects, readable, sandboxed, waiting, failed, checkups } = owner;
    const { id: chosen } = useChoice();
    const may = projects.filter(({ id }) => readable.includes(id) || sandboxed.includes(id));
    const [picked, setPicked] = useState<number | null>(null);
    const [left, setLeft] = useState<string[]>([]);
    const [wanted, setWanted] = useState<PlaceName>('sandbox');
    const [again, setAgain] = useState(false);
    const project = may.find(({ id }) => id === (picked ?? chosen)) ?? may[0];
    const places = (['sandbox', 'own_computer'] as const).filter(
        (place) => project && (place === 'sandbox' ? sandboxed : readable).includes(project.id),
    );
    const place = places.includes(wanted) ? wanted : places[0];
    const asked = lists.filter(({ key }) => !left.includes(key));
    const name = projects.find(({ id }) => id === waiting?.projects[0])?.name;
    if (waiting?.run) {
        return (
            <div className="flex items-start gap-3 rounded-xl border border-sign/30 bg-tint p-5" role="status">
                <span
                    aria-hidden
                    className="mt-1 size-4 shrink-0 animate-spin rounded-full border-2 border-sign/30 border-t-sign motion-reduce:animate-none"
                />
                <div>
                    <h2 className="font-medium">An agent checks {name} now</h2>
                    <p className="mt-1 text-sm text-muted">
                        It goes through the lists in the sandbox. This page fills in by itself.{' '}
                        <Link href={`/runs/${waiting.run}`} className="text-sign hover:underline">
                            Watch run #{waiting.run}
                        </Link>
                    </p>
                </div>
            </div>
        );
    }
    if (waiting?.command && !again) {
        return (
            <div className="rounded-xl border border-sign/30 bg-tint p-5">
                <h2 className="font-medium">Run this in your terminal</h2>
                <p className="mt-1 mb-3 text-sm text-muted">
                    Claude Code then goes through {waiting.topics.length === 1 ? 'the list' : 'the lists'} for {name} on
                    your own Claude plan. It takes several minutes, and this page fills in by itself.
                </p>
                <CommandBox command={waiting.command} />
                {waiting.refusal && (
                    <p role="alert" className="mt-3 text-sm text-stop">
                        {waiting.refusal}
                    </p>
                )}
                <button type="button" onClick={() => setAgain(true)} className="mt-3 text-sm text-sign hover:underline">
                    Check something else
                </button>
            </div>
        );
    }
    if (!project) {
        return (
            <p className="rounded-xl border border-dashed border-rule bg-white p-6 text-sm text-muted">
                {projects.length === 0
                    ? 'Add a project first. Then an agent can check it.'
                    : 'Your rules name no agent that studies these projects, and don’t let Claude Code on a person’s computer read them. Someone who writes rules can allow either.'}
            </p>
        );
    }
    const count = asked.reduce((sum, topic) => sum + topic.points.length, 0);
    return (
        <Form
            action="/security/checkups"
            method="post"
            options={{ preserveScroll: true }}
            onSuccess={() => setAgain(false)}
            className="rounded-xl border border-rule bg-white p-5 shadow-sm"
        >
            {({ errors, processing }) => (
                <>
                    <h2 className="font-medium">Check a project you already have</h2>
                    <p className="mt-1 mb-4 text-sm text-muted">
                        An agent reads the project and says which points are still open. It can only read, and nothing
                        changes until you start it.
                    </p>
                    <input type="hidden" name="project_id" value={project.id} />
                    {place && <input type="hidden" name="place" value={place} />}
                    {may.length > 1 && (
                        <div className="mb-4 flex flex-wrap gap-2" role="group" aria-label="Project">
                            {may.map(({ id, name }) => (
                                <button
                                    key={id}
                                    type="button"
                                    aria-pressed={id === project.id}
                                    onClick={() => setPicked(id)}
                                    className={pill(id === project.id)}
                                >
                                    <ProjectMark id={id} />
                                    {name}
                                </button>
                            ))}
                        </div>
                    )}
                    <p className="mb-2 text-sm font-medium">Lists to go through</p>
                    <div className="flex flex-wrap gap-2" role="group" aria-label="Lists to go through">
                        {lists.map(({ key, name }) => {
                            const on = !left.includes(key);
                            return (
                                <button
                                    key={key}
                                    type="button"
                                    aria-pressed={on}
                                    onClick={() => setLeft(on ? [...left, key] : left.filter((other) => other !== key))}
                                    className={pill(on)}
                                >
                                    <Icon name={topicIcon(key)} className="size-4" />
                                    {name}
                                    {on && <input type="hidden" name="topics[]" value={key} />}
                                </button>
                            );
                        })}
                    </div>
                    {places.length > 1 && (
                        <div className="mt-4">
                            <p className="mb-2 text-sm font-medium">Where the agent reads it</p>
                            <div className="flex flex-wrap gap-2" role="group" aria-label="Where the agent reads it">
                                {places.map((one) => (
                                    <button
                                        key={one}
                                        type="button"
                                        aria-pressed={one === place}
                                        onClick={() => setWanted(one)}
                                        className={pill(one === place)}
                                    >
                                        {PLACES[one].label}
                                    </button>
                                ))}
                            </div>
                        </div>
                    )}
                    <div className="mt-5 flex flex-wrap items-center gap-x-4 gap-y-2">
                        <button
                            type="submit"
                            disabled={processing || asked.length === 0 || !place}
                            className="flex min-h-11 items-center gap-2 rounded-lg bg-sign px-5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                        >
                            <Icon name="guard" />
                            {checkups.some((checkup) => checkup.project_id === project.id)
                                ? `Check ${project.name} again`
                                : `Check ${project.name}`}
                        </button>
                        <span className="text-sm text-muted">
                            {asked.length === 0
                                ? 'Pick at least one list.'
                                : `${points(count)}. ${place ? PLACES[place].note : ''}`}
                        </span>
                    </div>
                    {failed && <p className="mt-3 text-sm text-stop">The last check-up came to nothing: {failed}.</p>}
                    {(errors.project_id || errors.topics) && (
                        <p role="alert" className="mt-3 text-sm text-stop">
                            {errors.project_id || errors.topics}
                        </p>
                    )}
                </>
            )}
        </Form>
    );
}
