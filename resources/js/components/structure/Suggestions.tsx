import { Form, Link } from '@inertiajs/react';
import { useState } from 'react';

import type { Project } from '../../types';
import { SeverityBadge } from '../changes/Findings';
import { Text } from '../changes/Text';
import { Icon } from '../icons';
import { ProjectName } from '../projects/Mark';
import { groupOf, groups } from '../progress';
import type { Suggestion } from './types';

const sizes = { small: 1, medium: 2, large: 3, '': 0 };

/** How much work it is, as one to three bars beside the word. */
function Size({ size }: { size: Suggestion['size'] }) {
    return (
        <span className="flex items-center gap-1.5 text-xs text-muted capitalize">
            <span className="flex items-end gap-0.5" aria-hidden="true">
                {[1, 2, 3].map((bar) => (
                    <span
                        key={bar}
                        className={`w-1 rounded-sm ${bar <= sizes[size] ? 'bg-sign' : 'bg-rule'}`}
                        style={{ height: 4 + bar * 3 }}
                    />
                ))}
            </span>
            {size}
        </span>
    );
}

/** What a card says of a change to the structure, and of a security point that is open. */
const says = {
    structure: {
        why: 'What is in the way',
        places: 'Files it would change',
        start: 'Start this change',
        refuse: 'Not for us',
        reason: 'Why not? The next study is told, so it won’t suggest it again.',
        example: 'Such as: we replace this part soon',
        put: 'Turn it down',
        kept: 'the next study sees that it’s done',
        decided: 'Turned down',
    },
    security: {
        why: 'What was found',
        places: 'Where it was found',
        start: 'Fix it with a run',
        refuse: 'Set it aside',
        reason: 'Why is it fine as it is? The next check-up is told.',
        example: 'Such as: the server in front limits this',
        put: 'Set it aside',
        kept: 'the next check-up sees that it’s done',
        decided: 'Set aside',
    },
};

const saysOf = (suggestion: Suggestion) => (suggestion.point ? says.security : says.structure);

export function SuggestionCard({
    suggestion,
    project,
    mayDecide,
}: {
    suggestion: Suggestion;
    project: Project | undefined;
    mayDecide: boolean;
}) {
    const [refusing, setRefusing] = useState(false);
    const { id, places, kept_from_agents: kept } = suggestion;
    const words = saysOf(suggestion);
    return (
        <li className="rounded-xl border border-rule bg-white p-5 shadow-sm">
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1">
                {project && (
                    <span className="min-w-0 text-xs">
                        <ProjectName id={project.id} name={project.name} />
                    </span>
                )}
                {suggestion.weight ? <SeverityBadge severity={suggestion.weight} /> : <Size size={suggestion.size} />}
            </div>
            <h3 className="mt-1 font-medium break-words">
                <Text text={suggestion.title} />
            </h3>
            <dl className="mt-3 grid gap-3 text-sm sm:grid-cols-2">
                <div>
                    <dt className="text-xs text-muted">{words.why}</dt>
                    <dd className="mt-0.5 break-words">
                        <Text text={suggestion.why} />
                    </dd>
                </div>
                <div>
                    <dt className="text-xs text-muted">What to do</dt>
                    <dd className="mt-0.5 break-words">
                        <Text text={suggestion.change} />
                    </dd>
                </div>
            </dl>
            {places.length > 0 && (
                <ul className="mt-3 flex flex-wrap gap-1.5" aria-label={words.places}>
                    {places.map((place, index) => (
                        <li
                            key={index}
                            className={`flex max-w-full items-center gap-1 rounded-md px-2 py-1 font-mono text-xs break-all text-muted ${
                                kept.includes(place.path) ? 'bg-tint ring-1 ring-sign/30' : 'bg-paper'
                            }`}
                        >
                            {kept.includes(place.path) && (
                                <span className="shrink-0 text-sign" title="Your rules keep agents out of this file">
                                    <Icon name="lock" />
                                    <span className="sr-only">Protected: </span>
                                </span>
                            )}
                            <Text text={place.path} />
                            {place.line && `:${place.line}`}
                        </li>
                    ))}
                </ul>
            )}
            {kept.length > 0 && (
                <p className="mt-4 rounded-lg bg-paper p-3 text-sm">
                    <span className="font-medium">A person has to make this change.</span>{' '}
                    <span className="text-muted">
                        Your rules keep agents out of the files with a lock. Make it yourself, and {words.kept}.
                    </span>
                </p>
            )}
            {mayDecide && !refusing && (
                <div className="mt-4 flex flex-wrap items-center gap-3">
                    {suggestion.startable && (
                        <Link
                            href={`/runs/create?project_id=${suggestion.project_id}&suggestion=${id}`}
                            className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name="build" />
                            {words.start}
                        </Link>
                    )}
                    <button
                        type="button"
                        onClick={() => setRefusing(true)}
                        className="min-h-10 rounded-lg px-3 text-sm text-muted hover:bg-paper hover:text-ink"
                    >
                        {words.refuse}
                    </button>
                </div>
            )}
            {refusing && (
                <Form
                    action={`/suggestions/${id}/dismissal`}
                    method="post"
                    options={{ preserveScroll: true }}
                    className="mt-4 rounded-lg bg-paper p-3"
                >
                    {({ errors, processing }) => (
                        <>
                            <label htmlFor={`reason-${id}`} className="mb-1 block text-sm">
                                {words.reason}
                            </label>
                            <div className="flex flex-wrap gap-2">
                                <input
                                    id={`reason-${id}`}
                                    name="reason"
                                    maxLength={200}
                                    placeholder={words.example}
                                    className="h-10 min-w-0 flex-1 basis-56 rounded-lg border border-rule bg-white px-3 text-sm"
                                />
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="h-10 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                                >
                                    {words.put}
                                </button>
                                <button
                                    type="button"
                                    onClick={() => setRefusing(false)}
                                    className="h-10 rounded-lg px-3 text-sm text-muted hover:text-ink"
                                >
                                    Cancel
                                </button>
                            </div>
                            {errors.reason && <p className="mt-2 text-sm text-stop">{errors.reason}</p>}
                        </>
                    )}
                </Form>
            )}
        </li>
    );
}

/** What people decided about earlier ones, which each new study is told. */
export function Decided({ suggestions, projects }: { suggestions: Suggestion[]; projects: Project[] }) {
    return (
        <ul className="divide-y divide-rule rounded-xl border border-rule bg-white text-sm shadow-sm">
            {suggestions.map((suggestion) => {
                const { run } = suggestion;
                const group = groups.find((group) => run && group.key === groupOf[run.status]);
                const said = run?.merged ? 'Merged' : group?.key === 'done' ? 'Delivered' : group?.label;
                return (
                    <li key={suggestion.id} className="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-3">
                        <span className="min-w-0 flex-1 basis-56 break-words">
                            <Text text={suggestion.title} />
                            <span className="block text-xs text-muted">
                                {projects.find((project) => project.id === suggestion.project_id)?.name}
                                {suggestion.reason && (
                                    <>
                                        {' · '}
                                        <Text text={suggestion.reason} />
                                    </>
                                )}
                            </span>
                        </span>
                        {suggestion.state === 'started' && run ? (
                            <Link
                                href={`/runs/${run.id}`}
                                className="flex items-center gap-2 text-sign hover:underline"
                            >
                                <span className={`size-2 rounded-full ${group?.dot}`} />
                                {said}, run #{run.id}
                            </Link>
                        ) : (
                            <span className="flex items-center gap-2 text-muted">
                                <span className="size-2 rounded-full bg-rule" />
                                {saysOf(suggestion).decided}
                                {suggestion.decided_by && ` by ${suggestion.decided_by}`}
                            </span>
                        )}
                        {suggestion.state === 'started' && suggestion.startable && (
                            <Link
                                href={`/runs/create?project_id=${suggestion.project_id}&suggestion=${suggestion.id}`}
                                className="text-sign hover:underline"
                            >
                                Start again
                            </Link>
                        )}
                    </li>
                );
            })}
        </ul>
    );
}
