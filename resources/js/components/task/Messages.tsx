import { useState } from 'react';

import { Said } from '../Said';
import { Text } from '../changes/Text';
import { Icon } from '../icons';
import type { Figure } from './road';
import type { Message } from './talk';

/** How much of somebody's words shows before the rest is asked for. */
const MOST = 260;

/** What everyone at a task's road told the next, the newest first. */
export function Messages({ messages, figures }: { messages: Message[]; figures: Figure[] }) {
    return (
        <ol className="divide-y divide-rule">
            {messages.map((message) => (
                <li key={message.key} className="step-in grid grid-cols-[1.25rem_minmax(0,1fr)] gap-x-3 py-3 text-sm">
                    <Icon
                        name={figures.find(({ key }) => key === message.by)?.icon ?? 'person'}
                        className={`mt-0.5 size-5 ${message.bad ? 'text-stop' : 'text-sign'}`}
                    />
                    <div className="min-w-0">
                        <p className="font-semibold break-words">
                            {message.from} to {message.to}
                        </p>
                        {message.own ? (
                            <Words text={message.says} />
                        ) : (
                            <p className="break-words">
                                <Text text={message.says} />
                            </p>
                        )}
                        {message.link && (
                            <a
                                href={message.link.href}
                                className="mt-1 flex min-h-8 w-fit items-center gap-1 font-medium text-sign hover:underline"
                            >
                                {message.link.says}
                                <Icon name="arrow" className="size-4" />
                            </a>
                        )}
                    </div>
                </li>
            ))}
        </ol>
    );
}

/** Somebody's own words. Long ones are cut at a word until the rest is asked for. */
function Words({ text }: { text: string }) {
    const [all, setAll] = useState(false);
    const long = text.length > MOST * 1.2;
    const cut = text.slice(0, text.lastIndexOf(' ', MOST) + 1 || MOST).trimEnd();
    return (
        <>
            <div className={all ? 'max-h-96 overflow-y-auto' : ''}>
                <Said text={long && !all ? `${cut}…` : text} />
            </div>
            {long && (
                <button
                    type="button"
                    aria-expanded={all}
                    onClick={() => setAll(!all)}
                    className="min-h-8 font-medium text-sign hover:underline"
                >
                    {all ? 'Show less' : 'Read all of it'}
                </button>
            )}
        </>
    );
}
