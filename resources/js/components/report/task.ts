import type { Marks } from './marks';
import type { Picked } from './types';

/** The most characters the server takes for a task. */
export const LONGEST_TASK = 20_000;

/** The most of its first line, which also names the run and its pull request. */
const LONGEST_NAME = 110;

function named(titles: string[]): string {
    let name = `Fix: ${titles[0]}`;
    for (const [index, title] of titles.entries()) {
        if (index === 0) continue;
        const longer = `${name}; ${title}`;
        if (longer.length > LONGEST_NAME) return `${name}; and ${titles.length - index} more`;
        name = longer;
    }
    return name;
}

/**
 * The task of a run that does something about a report: what was picked of it, word for word, with the person's
 * notes. The person reads it and changes what they like before anything starts.
 */
export function taskOf({ run, commit, points, text }: Picked, { notes, more }: Marks): string {
    const where = `run ${run}${commit ? `, at commit ${commit.slice(0, 12)}` : ''}`;
    const extra = more.trim();
    const mine = extra && `What I add, which goes first where it says something else:\n\n${extra}`;
    if (points.length === 0) {
        return [
            `Do what the report of run ${run} suggests`,
            `An agent that could only read the code wrote the report below (${where}). Look up in the code what it says before you change anything. Where it is wrong, leave the code as it is and say so. Change nothing else.`,
            mine,
            '---',
            text?.trim(),
        ]
            .filter(Boolean)
            .join('\n\n');
    }
    const one = points.length === 1;
    return [
        named(points.map((point) => point.title)),
        `An agent that could only read the code found ${one ? 'this' : 'these points'} (${where}). Look ${one ? 'it' : 'each one'} up in the code before you change anything. ${one ? 'If it isn’t true' : 'If one isn’t true'}, leave the code as it is and say so. Change nothing else.`,
        mine,
        ...points.flatMap((point) => {
            const note = notes[point.number]?.trim();
            return ['---', point.text.trim(), note && `My note on this: ${note}`];
        }),
    ]
        .filter(Boolean)
        .join('\n\n');
}
