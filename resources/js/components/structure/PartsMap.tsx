import { useState } from 'react';

import { Text } from '../changes/Text';
import { Icon } from '../icons';
import { type Look, Picture } from '../projects/Picture';
import type { ProjectUse } from '../projects/columns';
import { type Mapped, type Part, type Suggestion, shows } from './types';

type Numbered = Part & { id: number };

const looks: Record<Look, string> = {
    plain: 'border-rule',
    chosen: 'border-sign ring-2 ring-sign/25',
    near: 'border-sign',
    far: 'border-rule opacity-45',
};

/** A project's parts and how they use each other, with the parts a suggestion is about marked. */
export function PartsMap({ project, open }: { project: Mapped; open: Suggestion[] }) {
    const [chosen, setChosen] = useState<number | null>(null);
    const parts: Numbered[] = project.parts.map((part, index) => ({ ...part, id: index + 1 }));
    const uses: ProjectUse[] = parts.flatMap((part) =>
        part.uses.flatMap((name) => {
            const used = parts.find((other) => other.name === name);
            return used
                ? [{ id: part.id * 100 + used.id, project_id: part.id, used_project_id: used.id, how: null }]
                : [];
        }),
    );
    const part = parts.find((part) => part.id === chosen);
    const about = (part: Part) => open.filter((suggestion) => shows(suggestion, part));
    if (parts.length === 0) return null;
    return (
        <>
            <Picture
                items={parts}
                uses={uses}
                chosen={chosen}
                choose={(id) => setChosen(id === chosen ? null : id)}
                card={(part, look) => {
                    const marks = about(part).length;
                    return (
                        <span
                            className={`flex h-14 items-center gap-2.5 rounded-xl border bg-white px-3 text-left shadow-sm transition-opacity ${looks[look]}`}
                        >
                            <Icon name="structure" className="size-5 shrink-0 text-muted" />
                            <span className="min-w-0 flex-1">
                                <span className="block truncate text-sm font-medium">
                                    <Text text={part.name} />
                                </span>
                                <span className="block truncate text-xs text-muted">
                                    <Text text={part.path ?? part.does} />
                                </span>
                            </span>
                            {marks > 0 && (
                                <span
                                    title={marks === 1 ? '1 suggestion' : `${marks} suggestions`}
                                    className="flex h-5 min-w-5 shrink-0 items-center justify-center rounded-full bg-amber px-1.5 text-xs font-medium"
                                >
                                    {marks}
                                    <span className="sr-only"> suggestions</span>
                                </span>
                            )}
                        </span>
                    );
                }}
            />
            <p className="mt-2 min-h-10 text-sm text-muted" role="status">
                {part ? (
                    <>
                        <span className="font-medium text-ink">
                            <Text text={part.name} />
                        </span>
                        : <Text text={part.does} />
                        {part.uses.length > 0 && ` Uses ${part.uses.join(', ')}.`}
                    </>
                ) : (
                    'An arrow goes from a part to what uses it. A yellow number counts the suggestions about it. Pick a part to see what it does.'
                )}
            </p>
        </>
    );
}
