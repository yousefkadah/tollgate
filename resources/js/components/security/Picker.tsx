import { useEffect, useState } from 'react';

import { send } from '../api';
import { Icon } from '../icons';
import { type Topic, points, topicIcon } from './types';

/** How long a person stops typing before their task is looked at. */
const PAUSE_MS = 400;

/** The lists a text is about, each by the word that says so. Empty until the server answered. */
export function useTopicsOf(text: string): Map<string, string> {
    const [found, setFound] = useState<Map<string, string>>(() => new Map());
    useEffect(() => {
        let current = true;
        const timer = setTimeout(() => {
            send('POST', '/security/topics', '', { text })
                .then((answer) => {
                    const topics = answer.topics as { key: string; word: string | null }[];
                    if (current) setFound(new Map(topics.map(({ key, word }) => [key, word ?? ''])));
                })
                // It only shows what the server does by itself when the run starts.
                .catch(() => {});
        }, PAUSE_MS);
        return () => {
            current = false;
            clearTimeout(timer);
        };
    }, [text]);
    return found;
}

/**
 * The security lists the agent gets for a task: those its words are about, by themselves, and any a
 * person adds. `sure` holds the lists it gets whatever the task says.
 */
export function SecurityPicker({ lists, text, sure }: { lists: Topic[]; text: string; sure: string[] }) {
    const found = useTopicsOf(text);
    const [added, setAdded] = useState<string[]>([]);
    const [read, setRead] = useState<string | null>(null);
    const given = (key: string) => found.has(key) || sure.includes(key);
    const on = lists.filter(({ key }) => given(key) || added.includes(key));
    const shown = on.find(({ key }) => key === read);
    const toggle = (key: string) => {
        setAdded(added.includes(key) ? added.filter((other) => other !== key) : [...added, key]);
        setRead(added.includes(key) ? null : key);
    };
    return (
        <fieldset className="mt-5">
            <legend className="mb-1 text-sm font-medium">Keep it safe</legend>
            <p className="mb-2 text-xs text-muted">
                {on.length > 0
                    ? 'The agent gets these security lists, and its change is held against them.'
                    : 'When your task is about one of these, the agent gets its security list. You can also add one.'}
            </p>
            {on
                .filter(({ key }) => !given(key))
                .map(({ key }) => (
                    <input key={key} type="hidden" name="security[]" value={key} />
                ))}
            <ul className="flex flex-wrap gap-2">
                {lists.map(({ key, name }) => {
                    const word = found.get(key);
                    const picked = added.includes(key);
                    const active = given(key) || picked;
                    return (
                        <li key={key}>
                            <button
                                type="button"
                                aria-pressed={active}
                                title={given(key) ? 'Show its points' : picked ? 'Take it out again' : 'Add this list'}
                                onClick={() => (given(key) ? setRead(read === key ? null : key) : toggle(key))}
                                className={`flex min-h-10 items-center gap-2 rounded-lg border px-3 py-1.5 text-left text-sm transition-colors ${
                                    active
                                        ? 'border-sign bg-tint font-medium text-sign'
                                        : 'border-dashed border-rule bg-white text-muted hover:border-sign/50 hover:text-ink'
                                }`}
                            >
                                <Icon name={topicIcon(key)} className="size-4 shrink-0" />
                                <span>
                                    {name}
                                    {word && (
                                        <span className="block text-xs font-normal text-muted">you wrote “{word}”</span>
                                    )}
                                </span>
                                {!given(key) && <Icon name={picked ? 'close' : 'plus'} className="size-3.5 shrink-0" />}
                            </button>
                        </li>
                    );
                })}
            </ul>
            {shown ? (
                <div className="mt-2 rounded-xl bg-paper p-3 text-sm">
                    <p className="font-medium">
                        {shown.name}: {points(shown.points.length)}
                    </p>
                    <ul className="mt-1 list-disc space-y-0.5 pl-5 text-muted">
                        {shown.points.map((point) => (
                            <li key={point.key}>{point.title}</li>
                        ))}
                    </ul>
                </div>
            ) : null}
        </fieldset>
    );
}
