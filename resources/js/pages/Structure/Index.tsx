import { Form, Link, usePoll } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import CommandBox from '../../components/CommandBox';
import Layout from '../../components/Layout';
import { Text } from '../../components/changes/Text';
import { Icon } from '../../components/icons';
import { ago } from '../../components/progress';
import { PartsMap } from '../../components/structure/PartsMap';
import { Decided, SuggestionCard } from '../../components/structure/Suggestions';
import type { Mapped, Suggestion } from '../../components/structure/types';
import { ProjectMark } from '../../components/projects/Mark';
import { useChoice } from '../../components/projects/choice';
import type { Project } from '../../types';

interface Owned {
    id: number;
    name: string;
    projects: Project[];
    /** The projects whose rules let a person's own Claude Code read them. */
    readable: number[];
    /** The projects whose rules name an agent that studies them in the sandbox. */
    sandboxed: number[];
    study: { id: number; summary: string; at: string; by: string | null; projects: Mapped[] } | null;
    suggestions: Suggestion[];
    /** This person's study under way: a run in the sandbox, or a command they run themself. */
    waiting: {
        id: number;
        projects: number[];
        run: number | null;
        command: string | null;
        refusal: string | null;
    } | null;
    /** Why this person's last study came to nothing. */
    failed: string | null;
    may_study: boolean;
}

const REFRESH_MS = 5000;

export default function Index({ organizations, mostProjects }: { organizations: Owned[]; mostProjects: number }) {
    const waiting = organizations.some((organization) => organization.waiting);
    const { start, stop } = usePoll(REFRESH_MS, { only: ['organizations'] }, { autoStart: false });
    useEffect(() => {
        if (waiting) start();
        else stop();
        return stop;
    }, [waiting, start, stop]);
    return (
        <Layout title="Structure">
            <h1 className="text-2xl font-semibold">Structure</h1>
            <p className="mt-1 mb-6 max-w-2xl text-sm text-muted">
                An agent reads your projects together, learns how they are built and suggests what would make them
                easier to change. It can only read. Nothing starts until you start it.
            </p>
            {organizations.map((organization) => (
                <Organization
                    key={organization.id}
                    organization={organization}
                    named={organizations.length > 1}
                    most={mostProjects}
                />
            ))}
        </Layout>
    );
}

function Organization({ organization, named, most }: { organization: Owned; named: boolean; most: number }) {
    const { projects, study, suggestions, may_study: mayStudy } = organization;
    const { id: chosen, project: narrowed } = useChoice();
    const [shown, setShown] = useState<number | null>(null);
    const open = suggestions.filter((suggestion) => suggestion.state === 'open');
    const decided = suggestions.filter((suggestion) => suggestion.state !== 'open');
    // A study reads several projects together. A chosen one shows alone, or not at all if it wasn't read.
    const read = study?.projects.filter((project) => chosen === null || project.id === chosen) ?? [];
    const mapped = read.find((project) => project.id === shown) ?? read[0];
    const name = (id: number) => projects.find((project) => project.id === id)?.name;
    return (
        <section className="mb-12 space-y-8" aria-label={organization.name}>
            {named && <h2 className="text-lg font-medium">{organization.name}</h2>}
            {mayStudy && <Ask organization={organization} most={most} />}
            {study && (
                <div>
                    <h2 className="text-lg font-medium">How they are built</h2>
                    <p className="mt-1 max-w-3xl break-words">
                        <Text text={study.summary} />
                    </p>
                    <p className="mt-1 mb-4 text-xs text-muted">
                        Read {ago(study.at)}
                        {study.by && ` for ${study.by}`}. An agent wrote this, so it can be wrong.
                    </p>
                    {narrowed && read.length === 0 && (
                        <p className="rounded-xl border border-dashed border-rule bg-white p-6 text-center text-sm text-muted">
                            The last study didn’t read {narrowed.name}. Ask for a new one to see how it is built.
                        </p>
                    )}
                    {read.length > 1 && (
                        <div className="mb-3 flex flex-wrap gap-2" role="group" aria-label="Project">
                            {read.map((project) => (
                                <button
                                    key={project.id}
                                    type="button"
                                    aria-pressed={project === mapped}
                                    onClick={() => setShown(project.id)}
                                    className={`flex min-h-10 items-center gap-2 rounded-lg border px-3 text-sm ${
                                        project === mapped
                                            ? 'border-sign bg-tint font-medium text-sign'
                                            : 'border-rule bg-white hover:bg-paper'
                                    }`}
                                >
                                    <ProjectMark id={project.id} />
                                    {name(project.id)}
                                </button>
                            ))}
                        </div>
                    )}
                    {mapped && (
                        <>
                            <p className="mb-3 max-w-3xl text-sm break-words text-muted">
                                <Text text={mapped.about} />
                            </p>
                            <PartsMap
                                key={mapped.id}
                                project={mapped}
                                open={open.filter((suggestion) => suggestion.project_id === mapped.id)}
                            />
                        </>
                    )}
                </div>
            )}
            {study && (
                <div>
                    <h2 className="mb-3 text-lg font-medium">
                        Suggestions <span className="text-muted">{open.length}</span>
                    </h2>
                    {open.length > 0 ? (
                        <ul className="space-y-3">
                            {open.map((suggestion) => (
                                <SuggestionCard
                                    key={suggestion.id}
                                    suggestion={suggestion}
                                    project={projects.find((project) => project.id === suggestion.project_id)}
                                    mayDecide={mayStudy}
                                />
                            ))}
                        </ul>
                    ) : (
                        <p className="rounded-xl border border-dashed border-rule bg-white p-6 text-center text-sm text-muted">
                            Nothing open. Study again after your projects have changed.
                        </p>
                    )}
                </div>
            )}
            {decided.length > 0 && (
                <div>
                    <h2 className="mb-1 text-lg font-medium">Decided</h2>
                    <p className="mb-3 text-sm text-muted">Each new study is told these, so it learns what you want.</p>
                    <Decided suggestions={decided} projects={projects} />
                </div>
            )}
        </section>
    );
}

const PLACES = {
    sandbox: {
        label: 'Tollgate’s sandbox',
        note: 'The agent your rules name reads them. It counts toward the budget.',
    },
    own_computer: { label: 'My computer', note: 'Uses some of your Claude plan.' },
};
type PlaceName = keyof typeof PLACES;

/** Asks for a study, and shows how the one under way is done. */
function Ask({ organization, most }: { organization: Owned; most: number }) {
    const { id, projects, readable, sandboxed, waiting, failed, study } = organization;
    const [chosen, setChosen] = useState(
        () => waiting?.projects ?? (sandboxed.length > 0 ? sandboxed : readable).slice(0, most),
    );
    const [wanted, setWanted] = useState<PlaceName>('sandbox');
    const [picking, setPicking] = useState(false);
    const may = projects.filter(({ id }) => readable.includes(id) || sandboxed.includes(id));
    // Every chosen project's rules must let the same agent read it.
    const places = (['sandbox', 'own_computer'] as const).filter((place) =>
        chosen.every((id) => (place === 'sandbox' ? sandboxed : readable).includes(id)),
    );
    const place = places.includes(wanted) ? wanted : places[0];
    if (waiting?.run) {
        const names = projects.filter((project) => waiting.projects.includes(project.id)).map(({ name }) => name);
        return (
            <div className="flex items-start gap-3 rounded-xl border border-sign/30 bg-tint p-5" role="status">
                <span
                    aria-hidden
                    className="mt-1 size-4 shrink-0 animate-spin rounded-full border-2 border-sign/30 border-t-sign motion-reduce:animate-none"
                />
                <div>
                    <h2 className="font-medium">An agent reads your projects now</h2>
                    <p className="mt-1 text-sm text-muted">
                        It reads {names.join(', ')} in the sandbox. This page fills in by itself.{' '}
                        <Link href={`/runs/${waiting.run}`} className="text-sign hover:underline">
                            Watch run #{waiting.run}
                        </Link>
                    </p>
                </div>
            </div>
        );
    }
    if (waiting?.command && !picking) {
        const names = projects.filter((project) => waiting.projects.includes(project.id)).map(({ name }) => name);
        return (
            <div className="rounded-xl border border-sign/30 bg-tint p-5">
                <h2 className="font-medium">Run this in your terminal</h2>
                <p className="mt-1 mb-3 text-sm text-muted">
                    Claude Code then reads {names.join(', ')} on your own Claude plan. It takes several minutes, and
                    this page fills in by itself.
                </p>
                <CommandBox command={waiting.command} />
                {waiting.refusal && (
                    <p role="alert" className="mt-3 text-sm text-stop">
                        {waiting.refusal}
                    </p>
                )}
                <button
                    type="button"
                    onClick={() => setPicking(true)}
                    className="mt-3 text-sm text-sign hover:underline"
                >
                    Pick other projects
                </button>
            </div>
        );
    }
    if (may.length === 0) {
        return (
            <p className="rounded-xl border border-dashed border-rule bg-white p-6 text-sm text-muted">
                {projects.length === 0
                    ? 'Add a project first. Then an agent can study it.'
                    : 'Your rules name no agent that studies these projects, and don’t let Claude Code on a person’s computer read them. Someone who writes rules can allow either.'}
            </p>
        );
    }
    return (
        <Form
            action="/studies"
            method="post"
            options={{ preserveScroll: true }}
            onSuccess={() => setPicking(false)}
            className="rounded-xl border border-rule bg-white p-5 shadow-sm"
        >
            {({ errors, processing }) => (
                <>
                    <input type="hidden" name="organization_id" value={id} />
                    {place && <input type="hidden" name="place" value={place} />}
                    <fieldset>
                        <legend className="mb-2 text-sm font-medium">Projects to read together</legend>
                        <div className="flex flex-wrap gap-2">
                            {may.map((project) => (
                                <label
                                    key={project.id}
                                    className="flex min-h-10 cursor-pointer items-center gap-2 rounded-lg border border-rule px-3 text-sm hover:bg-paper has-checked:border-sign has-checked:bg-tint"
                                >
                                    <input
                                        type="checkbox"
                                        name="projects[]"
                                        value={project.id}
                                        checked={chosen.includes(project.id)}
                                        onChange={(event) =>
                                            setChosen(
                                                event.target.checked
                                                    ? [...chosen, project.id]
                                                    : chosen.filter((other) => other !== project.id),
                                            )
                                        }
                                    />
                                    {project.name}
                                </label>
                            ))}
                        </div>
                    </fieldset>
                    {chosen.length > 0 && places.length > 1 && (
                        <div className="mt-4">
                            <p className="mb-2 text-sm font-medium">Where the agent reads them</p>
                            <div className="flex flex-wrap gap-2" role="group" aria-label="Where the agent reads them">
                                {places.map((name) => (
                                    <button
                                        key={name}
                                        type="button"
                                        aria-pressed={name === place}
                                        onClick={() => setWanted(name)}
                                        className={`min-h-10 rounded-lg border px-4 text-sm ${
                                            name === place
                                                ? 'border-sign bg-tint font-medium text-sign'
                                                : 'border-rule bg-white hover:bg-paper'
                                        }`}
                                    >
                                        {PLACES[name].label}
                                    </button>
                                ))}
                            </div>
                        </div>
                    )}
                    <div className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-2">
                        <button
                            type="submit"
                            disabled={processing || chosen.length === 0 || chosen.length > most || !place}
                            className="flex min-h-11 items-center gap-2 rounded-lg bg-sign px-5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                        >
                            <Icon name="structure" />
                            {study ? 'Study again' : 'Study my projects'}
                        </button>
                        <span className="text-sm text-muted">
                            {chosen.length > most
                                ? `At most ${most} at once.`
                                : place
                                  ? PLACES[place].note
                                  : 'Your rules don’t let one agent read all of these. Pick fewer.'}
                        </span>
                    </div>
                    {failed && <p className="mt-3 text-sm text-stop">The last study came to nothing: {failed}.</p>}
                    {errors.projects && (
                        <p role="alert" className="mt-3 text-sm text-stop">
                            {errors.projects}
                        </p>
                    )}
                </>
            )}
        </Form>
    );
}
