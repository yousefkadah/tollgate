import type { IconName } from '../icons';
import type { Files, Harness, Length, Reads, Start, Taught, Way, WayKey } from './types';

/** The questions about an agent on a project, as stops on its way through. */
export type Stop = 'read' | 'do' | 'closed' | 'checks';

export const stops: { key: Stop; icon: IconName; asks: string }[] = [
    { key: 'read', icon: 'lessons', asks: 'What does it read?' },
    { key: 'do', icon: 'build', asks: 'What can it do?' },
    { key: 'closed', icon: 'lock', asks: 'What is closed to it?' },
    { key: 'checks', icon: 'guard', asks: 'Who checks it?' },
];

export const ways: Record<WayKey, { name: string; from: string; agent: string }> = {
    page: { name: 'Claude Code', from: 'on your computer, with the button', agent: 'claude-code' },
    terminal: { name: 'Claude Code', from: 'on your computer, in a terminal', agent: 'claude-code' },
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
    if (reads === 'codex') return `${file.path} is too long: Codex stops reading after 32 KB and never sees the rest.`;
    if (reads === 'handed') {
        return file.characters > limit
            ? `${file.path} is ${times(file.characters, limit)} as long as it may be, so the agent starts without it and has to look things up.`
            : `${file.path} doesn’t fit in with the others, so the agent starts without it and has to look things up.`;
    }
    return `${file.path} is ${times(file.characters, limit)} as long as it should be. All of it is read at every start: that uses up your plan, and the more it says, the less each line counts.`;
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

/** Something that keeps an agent from doing well here, and the stop it is at. */
export interface Fix {
    stop: Stop;
    /** The file that is too long, or null if no check looks at a change. */
    file: Start | null;
}

/** What is to be fixed about how an agent started this way works here. */
export function toFix(harness: Harness, files: Files | undefined, way: Way): Fix[] {
    const long = files ? given(files, way).filter((file) => file.over) : [];
    return [
        ...long.map((file): Fix => ({ stop: 'read', file })),
        ...(harness.checked.checks.length === 0 ? [{ stop: 'checks', file: null } satisfies Fix] : []),
    ];
}

/** Whether an agent can go to work here, in a few words. */
export function verdict(
    harness: Harness,
    files: Files | undefined,
    way: Way,
): { tone: 'fine' | 'fix' | 'looking' | 'unread'; says: string } {
    if (files === undefined) return { tone: 'looking', says: 'Looking at it' };
    if (files.problem) return { tone: 'unread', says: 'Its code can’t be read' };
    const fixes = toFix(harness, files, way).length;
    return fixes === 0
        ? { tone: 'fine', says: 'Ready' }
        : { tone: 'fix', says: `Ready, with ${count(fixes, 'thing')} to fix` };
}

const numbers = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven', 'Eight', 'Nine'];

/** The answer at a stop, in one sentence. */
export function says(stop: Stop, harness: Harness, files: Files | undefined, way: Way): string {
    switch (stop) {
        case 'read': {
            if (way.reads === 'unknown') return 'It reads your task. What else it reads is up to your own program.';
            if (files === undefined) return 'Tollgate is looking at what it reads.';
            if (files.problem) return 'Tollgate can’t see what it would read.';
            const read = given(files, way);
            if (read.length === 0) return 'It reads your task. The project has no instructions for it.';
            const long = read.filter((file) => file.over).length;
            if (long === 0) return `It reads your task and ${count(read.length, 'file')} of instructions.`;
            if (way.reads === 'handed') {
                return long === read.length
                    ? 'It reads your task. Your instructions stay out.'
                    : `It reads your task and ${count(read.length - long, 'file')} of instructions. ${numbers[long] ?? long} more ${long === 1 ? 'stays' : 'stay'} out.`;
            }
            return read.length === 1
                ? 'It reads your task, and instructions that are too long for it.'
                : `It reads your task and ${count(read.length, 'file')} of instructions. ${numbers[long] ?? long} ${long === 1 ? 'is' : 'are'} too long.`;
        }
        case 'do':
            if (way.key === 'page') return 'It changes files in its own copy, and nothing else.';
            return way.key === 'terminal'
                ? 'It changes files in its own copy and runs commands. You sit beside it.'
                : 'It changes files and runs commands, shut in a sandbox of its own.';
        case 'closed': {
            const { protected: closed, writable } = harness.kept_in;
            if (closed.length > 0) return `${count(closed.length, 'place')} can’t change, whatever it is told.`;
            return writable.some((level) => !level.includes('**'))
                ? 'It can only write where the rules let it.'
                : 'Nothing is closed: it may change any file.';
        }
        case 'checks': {
            const { checks, reviewers } = harness.checked;
            if (checks.length === 0) return 'No check looks at its change. Only you do.';
            const others = reviewers.length > 0 ? ` and ${count(reviewers.length, 'other agent')}` : '';
            const look = checks.length + reviewers.length === 1 ? 'looks' : 'look';
            return `${count(checks.length, 'check')}${others} ${look} at its change, and then you.`;
        }
    }
}

/** One thing to know at a stop, or one that an agent doesn't have. */
export interface Line {
    icon: IconName;
    text: string;
    off?: boolean;
}

/** `of` as a sentence lists it: `a, b and c`, or `a, b, c and 2 more`. */
export function listed(of: string[], most = 3): string {
    const shown = of.length > most ? [...of.slice(0, most), `${of.length - most} more`] : of;
    return shown.length < 2 ? shown.join() : `${shown.slice(0, -1).join(', ')} and ${shown[shown.length - 1]}`;
}

/** The little that is worth knowing at a stop before anyone asks for all of it. */
export function lines(stop: Stop, harness: Harness, files: Files | undefined, way: Way): Line[] {
    switch (stop) {
        case 'read': {
            const read = files ? given(files, way) : [];
            const whole = way.reads === 'handed' ? read.filter((file) => !file.over) : read;
            const { on, kept } = harness.lessons;
            return [
                { icon: 'ticket', text: 'Your task, with its ticket' },
                ...(whole.length > 0
                    ? [
                          {
                              icon: 'megaphone',
                              text: `Your instructions: ${listed(whole.map(({ path }) => path))}`,
                          } as const,
                      ]
                    : []),
                on !== false && kept > 0
                    ? { icon: 'retry', text: `${count(kept, 'lesson')} from earlier runs` }
                    : { icon: 'retry', text: 'No lessons from earlier runs yet', off: true },
            ];
        }
        case 'do':
            return [
                { icon: 'folder', text: 'Its own copy of the code' },
                way.key === 'page'
                    ? { icon: 'terminal', text: 'No commands', off: true }
                    : way.key === 'terminal'
                      ? { icon: 'terminal', text: 'Commands, and it asks you before it does more than that' }
                      : { icon: 'terminal', text: 'Any command, in a sandbox that is thrown away afterwards' },
                way.key === 'terminal'
                    ? { icon: 'integrations', text: 'The internet, where you let it' }
                    : { icon: 'integrations', text: 'No internet', off: true },
                ...(inSandbox(way) && harness.services > 0
                    ? [
                          {
                              icon: 'layers',
                              text: `${count(harness.services, 'service')} of its own, such as a database`,
                          } as const,
                      ]
                    : []),
            ];
        case 'closed': {
            const { protected: closed, sensitive, max_changed_files: most } = harness.kept_in;
            return [
                ...(closed.length > 0 ? [{ icon: 'lock', text: inWords(closed) ?? listed(closed) } as const] : []),
                ...(sensitive.length > 0
                    ? [
                          {
                              icon: 'eye',
                              text: `${count(sensitive.length, 'more', 'more')} ${sensitive.length === 1 ? 'is' : 'are'} sensitive: a change there counts as riskier`,
                          } as const,
                      ]
                    : []),
                ...(most !== null
                    ? [{ icon: 'copy', text: `At most ${count(most, 'file')} in one change` } as const]
                    : []),
            ];
        }
        case 'checks': {
            const { checks, reviewers, security } = harness.checked;
            return [
                ...(checks.length > 0 ? [{ icon: 'check', text: listed(checks, 5) } as const] : []),
                ...(reviewers.length > 0
                    ? [{ icon: 'analyze', text: `Other agents that look for mistakes: ${listed(reviewers)}` } as const]
                    : []),
                ...(security ? [{ icon: 'guard', text: 'Your security lists, point by point' } as const] : []),
                { icon: 'people', text: 'Nothing is delivered without a person’s yes' },
            ];
        }
    }
}

/** What people call the places that rules often close. */
const places: [RegExp, string][] = [
    [/(^|\/)(tests?|specs?|__tests__)(\/|$)/i, 'the tests'],
    [/^\.github(\/|$)/, 'the GitHub workflows'],
    [/^(\.gitlab-ci\.yml|bitbucket-pipelines\.yml|azure-pipelines\.yml)$/, 'the pipeline'],
    [/(^|\/)migrations(\/|$)/, 'the changes to the database'],
    [/(^|\/)\.env/, 'the settings of each computer'],
    [
        /(^|\/)(package(-lock)?\.json|composer\.(json|lock)|Cargo\.(toml|lock)|pubspec\.(yaml|lock)|.*-lock\.yaml|.*\.lock)$/,
        'the list of packages',
    ],
    [/(^|\/)(CLAUDE|AGENTS|GEMINI)\.md$|^\.claude(\/|$)/, 'what agents are told'],
];

/** A few of `paths` as people call them: `The tests and the GitHub workflows, for example`. */
export function inWords(paths: string[]): string | null {
    const named = [...new Set(places.filter(([is]) => paths.some((path) => is.test(path))).map(([, name]) => name))];
    if (named.length === 0) return null;
    const some = named.slice(0, 3);
    const words = listed(some);
    return `${words[0].toUpperCase()}${words.slice(1)}${paths.length > some.length ? ', for example' : ''}`;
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
