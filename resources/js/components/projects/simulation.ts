import type { Project } from '../../types';
import type { LoopWay, Movement, Place } from '../map/LoopScene';
import type { NoteRow, Tone } from '../map/drawing';

/** What a simulation needs to know of a project: its rules, and where its changes go. */
export interface Simulated {
    branch: string;
    checks: { name: string }[];
    /** The checks that don't notice broken code. */
    blind: string[];
    protected: string[];
    sensitive: string[];
    wait_for: string[];
    host: Project['code_host'];
    hostName: string;
}

export type What = 'works' | 'breaks' | 'protected' | 'sensitive';

/** One moment of a simulated run. */
export interface Scene {
    at: Place;
    tone: Tone;
    title: string;
    text: string;
    moving: Movement[];
    /** The way taken to get here, drawn as gone from then on. */
    way?: LoopWay;
    gate: 'idle' | 'open' | 'bad';
    checks: 'off' | 'busy' | 'passed' | 'bad';
    note?: { title: string; rows: NoteRow[] };
}

/** The pattern that says most: one for tests, if there is one. */
const example = (patterns: string[]) => patterns.find((pattern) => /test|spec/i.test(pattern)) ?? patterns[0];

/** What an agent might do that this project's rules answer differently. */
export function choices(project: Simulated): { what: What; label: string }[] {
    return [
        { what: 'works', label: 'It writes a good change' },
        { what: 'breaks', label: 'It breaks the code' },
        ...(project.protected.length > 0
            ? [{ what: 'protected' as const, label: `It edits ${example(project.protected)}` }]
            : []),
        ...(project.sensitive.length > 0
            ? [{ what: 'sensitive' as const, label: `It changes ${project.sensitive[0]}` }]
            : []),
    ];
}

const listed = (names: string[]) =>
    names.length < 2 ? (names[0] ?? '') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;

/** What happens then, from the agent's first look to where the change ends. */
export function simulate(what: What, project: Simulated): Scene[] {
    const names = project.checks.map((check) => check.name);
    const seeing = names.filter((name) => !project.blind.includes(name));
    const touched =
        what === 'protected' ? example(project.protected) : what === 'sensitive' ? project.sensitive[0] : null;
    const agent: Scene = {
        at: 'agent',
        tone: 'now',
        title: 'An agent works on a copy',
        text: `It gets a sealed copy of ${project.branch} and the task. It never touches your folder.`,
        moving: [{ way: 'talk', kind: 'talk', both: true }],
        way: 'seal',
        gate: 'idle',
        checks: 'off',
    };
    if (what === 'protected') {
        return [
            agent,
            {
                at: 'gate',
                tone: 'bad',
                title: 'Stopped at the gate',
                text: `${touched} is protected. The whole change is refused, before any check runs and before you see it.`,
                moving: [],
                way: 'patch',
                gate: 'bad',
                checks: 'off',
                note: { title: 'It changed', rows: [{ text: touched!, mark: 'no' }] },
            },
        ];
    }
    const gate: Scene = {
        at: 'gate',
        tone: 'now',
        title: 'Tollgate looks at every changed file',
        text: 'It compares the files itself and doesn’t take the agent’s word. None is protected, so the change goes on.',
        moving: [{ way: 'patch', kind: 'change' }],
        way: 'patch',
        gate: 'open',
        checks: 'off',
        note: { title: 'It changed', rows: [{ text: touched ?? 'files it may change', mark: 'ok' }] },
    };
    const running: Scene = {
        at: 'checks',
        tone: 'now',
        title: 'Your checks run in a clean room',
        text: `${listed(names)}, on the exact change, with no internet.`,
        moving: [{ way: 'through', kind: 'change' }],
        way: 'through',
        gate: 'open',
        checks: 'busy',
        note: { title: 'Your checks', rows: names.slice(0, 4).map((text) => ({ text, mark: 'busy' })) },
    };
    if (what === 'breaks' && seeing.length === 0) {
        return [
            agent,
            gate,
            running,
            {
                at: 'you',
                tone: 'bad',
                title: 'Broken code reaches you, marked as passed',
                text: `${listed(names)} ${names.length === 1 ? 'doesn’t' : 'don’t'} notice broken code: Tollgate tried it. Only your own eyes are left, so this project can’t be added like this.`,
                moving: [{ way: 'result', kind: 'result' }],
                way: 'result',
                gate: 'open',
                checks: 'passed',
            },
        ];
    }
    if (what === 'breaks') {
        return [
            agent,
            gate,
            {
                ...running,
                tone: 'bad',
                title: 'Your checks catch it',
                text:
                    `${listed(seeing)} ${seeing.length === 1 ? 'notices' : 'can notice'} broken code: Tollgate tried it. The change ends here and never reaches you.` +
                    (project.blind.length > 0 ? ` ${listed(project.blind)} would have let it through.` : ''),
                moving: [],
                checks: 'bad',
                note: {
                    title: 'Your checks',
                    rows: names.slice(0, 4).map((text) => ({ text, mark: project.blind.includes(text) ? 'ok' : 'no' })),
                },
            },
        ];
    }
    const here = project.host === 'local';
    return [
        agent,
        gate,
        running,
        {
            at: 'you',
            tone: 'you',
            title: 'You decide',
            text: touched
                ? `They pass. The change touches ${touched}, which adds to its risk, so read that part closely. Nothing goes on without your yes.`
                : 'They pass, so you read the exact change. Nothing goes on without your yes.',
            moving: [{ way: 'result', kind: 'result' }],
            way: 'result',
            gate: 'open',
            checks: 'passed',
        },
        {
            at: 'host',
            tone: 'done',
            title: here ? 'It goes to your folder' : `It arrives on ${project.hostName}`,
            text: here
                ? 'One command puts it on a new branch there. The run’s page then says what is left, up to the merge.'
                : `As a pull request into ${project.branch}. ` +
                  (project.wait_for.length > 0
                      ? `It is ready once ${listed(project.wait_for)} ${project.wait_for.length === 1 ? 'passes' : 'pass'} there too.`
                      : 'You merge it there.'),
            moving: [{ way: 'ship', kind: 'change' }],
            way: 'ship',
            gate: 'open',
            checks: 'passed',
        },
    ];
}
