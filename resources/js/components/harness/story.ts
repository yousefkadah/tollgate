import type { IconName } from '../icons';
import type { Files, Harness, Length, Reads, Start, Taught, Way, WayKey } from './types';

/** The places an agent passes on its way through a project. */
export type Station = 'told' | 'use' | 'kept' | 'checked' | 'learned';

export const stations: { key: Station; icon: IconName; title: string }[] = [
    { key: 'told', icon: 'megaphone', title: 'Told' },
    { key: 'use', icon: 'build', title: 'Can use' },
    { key: 'kept', icon: 'lock', title: 'Kept in' },
    { key: 'checked', icon: 'guard', title: 'Checked' },
    { key: 'learned', icon: 'lessons', title: 'Learned' },
];

export const ways: Record<WayKey, { name: string; from: string; agent: string }> = {
    page: { name: 'Claude Code', from: 'with the button', agent: 'claude-code' },
    terminal: { name: 'Claude Code', from: 'in your terminal', agent: 'claude-code' },
    'claude-code': { name: 'Claude Code', from: 'in the sandbox', agent: 'claude-code' },
    codex: { name: 'Codex', from: 'in the sandbox', agent: 'codex' },
    gemini: { name: 'Gemini', from: 'in the sandbox', agent: 'gemini' },
    acp: { name: 'Your agent', from: 'over ACP', agent: 'acp' },
    command: { name: 'Your command', from: 'in the sandbox', agent: 'command' },
};

export const count = (number: number, one: string, many = `${one}s`) =>
    `${number.toLocaleString('en-US')} ${number === 1 ? one : many}`;

/** The files an agent started this way is given, in the order it reads them. */
export function given(files: Files, way: Way): Start[] {
    return way.reads === 'unknown' ? [] : (files.given[way.reads] ?? []);
}

export function limitOf(files: Files, way: Way): number | null {
    return way.reads === 'unknown' ? null : (files.limits[way.reads] ?? null);
}

/** A limit as a road sign says it. Codex counts bytes, by the 1,024. */
export const onASign = (limit: number) => `${limit % 1024 === 0 ? limit / 1024 : Math.round(limit / 1000)}k`;

/** What the line through the lengths means. */
export function lineSays(reads: Reads, limit: number): string {
    if (reads === 'codex') return 'Codex stops reading here, after 32 KB';
    return reads === 'handed'
        ? `Tollgate leaves out a file with more than ${count(limit, 'character')}`
        : `Too long from ${count(limit, 'character')} on`;
}

/** How many times the limit a file is, in words: `11 times`, or `1.4 times` while that says more. */
export function times(characters: number, limit: number): string {
    const ratio = characters / limit;
    return `${ratio >= 10 ? Math.round(ratio) : Math.max(1.1, Math.round(ratio * 10) / 10)} times`;
}

/** What a file that is too long means for the agent that is given it. */
export function tooLong(file: Start, reads: Reads, limit: number): string {
    if (reads === 'codex') return `Codex stops reading after 32 KB. It never sees the rest of ${file.path}.`;
    if (reads === 'handed') {
        const why =
            file.characters > limit
                ? `is ${times(file.characters, limit)} as long as a file may be here`
                : 'doesn’t fit in with the others';
        return `${file.path} ${why}, so it stays out. Claude Code is told to look up in it what your task touches.`;
    }
    return `${file.path} is ${times(file.characters, limit)} the length from which Claude Code itself warns. All of it is read at every start: it uses up tokens, and the more it says, the less each line counts.`;
}

/** The skills and commands among a project's files, each named once. */
export function skills(files: Files): string[] {
    const names = files.list
        .filter((file) => file.kind === 'skill')
        .map(({ path }) => {
            const parts = path.split('/');
            const at = parts.findIndex((part) => /^(skills|commands|agents|prompts|workflows)$/i.test(part));
            const rest = parts.slice(at + 1);
            const folder = parts[at]?.toLowerCase();
            if (folder === 'skills') return rest[0];
            const name = rest.join('/').replace(/(\.prompt)?\.[a-z]+$/i, '');
            return folder === 'commands' ? `/${name}` : name;
        });
    return [...new Set(names)].filter(Boolean);
}

/** Whether an agent started this way may use the project's own skills, settings and tool servers. */
export const usesSetup = (way: Way) => way.key !== 'page';

/** Whether it works in Tollgate's sandbox, and not on the computer of whoever starts it. */
export const inSandbox = (way: Way) => way.key !== 'page' && way.key !== 'terminal';

/** Whether something at a station asks for a look. */
export function warns(station: Station, harness: Harness, files: Files | undefined, way: Way): boolean {
    if (station === 'told') return files !== undefined && given(files, way).some((file) => file.over);
    return station === 'checked' && harness.checked.checks.length === 0;
}

/** What happens to an agent at a station, in one sentence. */
export function says(station: Station, harness: Harness, files: Files | undefined, way: Way): string {
    switch (station) {
        case 'told': {
            if (way.reads === 'unknown') return 'It is told your task. What else it reads is up to your own program.';
            if (files === undefined) return 'Tollgate is looking at what the project tells it.';
            if (files.problem) return 'Tollgate can’t see what the project tells it.';
            const read = given(files, way);
            if (read.length === 0)
                return `It is told your task. The project has no instructions ${ways[way.key].name} reads.`;
            const over = read.filter((file) => file.over).length;
            if (way.reads === 'handed' && over > 0) {
                if (over === read.length)
                    return 'It is told your task. The project’s instructions are too long to come along.';
                const rest =
                    over === 1 ? 'Another one is too long and stays out.' : `${over} more are too long and stay out.`;
                return `It gets ${count(read.length - over, 'file')} with your task. ${rest}`;
            }
            const length = read.reduce((sum, file) => sum + file.characters, 0);
            const several = count(read.length, 'file');
            return over > 0
                ? `It takes in ${several} before your task, and ${over === 1 ? 'one is' : `${over} are`} too long.`
                : `It takes in ${several} before your task, ${count(length, 'character')} in all.`;
        }
        case 'use':
            if (way.key === 'page') return 'It can read and change files. It runs no commands and has no internet.';
            if (way.key === 'terminal') return 'It can do what you let it, on your own computer.';
            return harness.services > 0
                ? `It can run commands, beside ${count(harness.services, 'service')} of its own. It has no internet.`
                : 'It can run commands in a sandbox of its own. It has no internet.';
        case 'kept': {
            const { protected: closed, writable } = harness.kept_in;
            if (closed.length > 0) return `${count(closed.length, 'path')} can’t change, whatever it is told.`;
            return writable.some((level) => !level.includes('**'))
                ? 'It can only write where the rules let it.'
                : 'It may change any file of the project.';
        }
        case 'checked': {
            const { checks, reviewers } = harness.checked;
            if (checks.length === 0) return 'No check runs on its change. Only you look at it.';
            const and = reviewers.length > 0 ? ` and ${count(reviewers.length, 'reviewing agent')}` : '';
            return `${count(checks.length, 'check')}${and} look at its change before you do.`;
        }
        case 'learned': {
            const { first } = harness.learned;
            if (first.of === 0) return 'Nothing yet: no first attempt has got as far as its checks.';
            return `${first.passed} of ${count(first.of, 'first attempt')} passed the checks.`;
        }
    }
}

/** The projects of a list, those with something too long first and the ones not looked at last. */
export function byLength<T extends { id: number; name: string }>(projects: T[], lengths: Length[]): T[] {
    const rank = (project: T) => {
        const length = lengths.find((one) => one.project_id === project.id);
        if (length?.longest) return length.longest.over ? 0 : 1;
        return length?.problem ? 2 : 3;
    };
    const long = (project: T) => lengths.find((one) => one.project_id === project.id)?.longest?.characters ?? 0;
    return [...projects].sort((a, b) => rank(a) - rank(b) || long(b) - long(a) || a.name.localeCompare(b.name));
}

/** What a change to agents' files means, beside its approval. */
export function taught(files: Taught[]): string[] {
    const kinds = new Set(files.map((file) => file.kind));
    return [
        ...(kinds.has('instructions') || kinds.has('skill')
            ? ['Later agents go by what these files say. Read them as if you wrote them.']
            : []),
        ...(kinds.has('setup')
            ? [
                  'Settings, hooks and tool servers can start programs on the computer of whoever opens the project with an agent.',
              ]
            : []),
    ];
}
