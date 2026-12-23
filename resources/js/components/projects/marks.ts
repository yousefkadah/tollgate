export interface Mark {
    letters: string;
    color: string;
}

/**
 * Dark enough for white letters. Amber and red are left out, since those say that something waits or
 * went wrong, and so is the blue of everything one can press.
 */
export const COLORS = ['#0f6e56', '#7a3e9d', '#8a4b14', '#a3296b', '#0b6478', '#55651a', '#4a4f63', '#5b4636'];

interface Named {
    id: number;
    name: string;
    organization_id: number;
}

/** What `name` could be shortened to, the best first. */
function* shortenings(name: string): Generator<string> {
    const words = name
        .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
        .split(/[^\p{L}\p{N}]+/u)
        .filter(Boolean)
        .map((word) => Array.from(word.toUpperCase()));
    const [first = ['?'], ...rest] = words;
    // The first letters of two words, then the first letter with each later one.
    for (const word of rest) yield first[0] + word[0];
    for (const letter of first.slice(1)) yield first[0] + letter;
    for (const word of rest) for (const letter of word.slice(1)) yield first[0] + letter;
    for (let number = 2; ; number++) yield `${first[0]}${number}`;
}

/**
 * Two letters and a color for each project, by its ID. They go by the order the projects of an
 * organization were added, so everyone there sees the same ones, and a new project changes no other's.
 */
export function marksOf(projects: Named[]): Map<number, Mark> {
    const marks = new Map<number, Mark>();
    const taken = new Map<number, Set<string>>();
    for (const project of [...projects].sort((a, b) => a.id - b.id)) {
        const used = taken.get(project.organization_id) ?? new Set<string>();
        taken.set(project.organization_id, used);
        for (const letters of shortenings(project.name)) {
            if (used.has(letters)) continue;
            marks.set(project.id, { letters, color: COLORS[used.size % COLORS.length] });
            used.add(letters);
            break;
        }
    }
    return marks;
}
