import { describe, expect, it } from 'vite-plus/test';

import {
    byLength,
    given,
    inWords,
    lines,
    listed,
    says,
    skills,
    stops,
    taught,
    times,
    toFix,
    tooLong,
    verdict,
} from './story';
import type { Files, Harness, Length, Start, Way, WayKey } from './types';

const files: Files = {
    problem: null,
    list: [
        { path: '.claude/commands/db/reset.md', kind: 'skill', may_change: true },
        { path: '.claude/settings.json', kind: 'setup', may_change: true },
        { path: '.claude/skills/release/SKILL.md', kind: 'skill', may_change: true },
        { path: '.claude/skills/release/notes.md', kind: 'skill', may_change: true },
        { path: '.github/prompts/ship.prompt.md', kind: 'skill', may_change: true },
        { path: 'CLAUDE.md', kind: 'instructions', may_change: true },
    ],
    more: 0,
    given: {
        claude: [
            { path: 'CLAUDE.md', through: null, characters: 60_000, over: true, shorter: null },
            { path: 'docs/style.md', through: 'CLAUDE.md', characters: 900, over: false, shorter: null },
        ],
        codex: [{ path: 'AGENTS.md', through: null, characters: 1200, over: false, shorter: null }],
        gemini: [],
        handed: [
            { path: 'CLAUDE.md', through: null, characters: 60_000, over: true, shorter: null },
            { path: 'docs/style.md', through: 'CLAUDE.md', characters: 900, over: false, shorter: null },
        ],
    },
    limits: { claude: 40_000, codex: 32_768, handed: 40_000 },
};

const harness: Harness = {
    project: { id: 1, name: 'shop' },
    readable: true,
    may_start: true,
    ways: [],
    usual: 'page',
    lessons: { on: true, kept: 2 },
    services: 0,
    kept_in: {
        writable: [['**']],
        protected: ['tests/**'],
        sensitive: ['db/**'],
        max_changed_files: null,
        budget_cents: null,
    },
    checked: { checks: ['tests', 'lint'], reviewers: ['security'], security: false },
    learned: { first: { passed: 3, of: 4 }, sent_back: 1, delivered: 3 },
};

const way = (key: WayKey, reads: Way['reads']): Way => ({ key, reads });
const page = way('page', 'handed');
const terminal = way('terminal', 'claude');

const unchecked = { ...harness, checked: { checks: [], reviewers: [], security: false } };

describe('what an agent reads', () => {
    it('depends on how it starts', () => {
        expect(given(files, terminal)).toHaveLength(2);
        expect(says('read', harness, files, page)).toBe(
            'It reads your task and 1 file of instructions. One more stays out.',
        );
        const [long, short] = files.given.handed!;
        const handed = (...read: Start[]) => says('read', harness, { ...files, given: { handed: read } }, page);
        expect(handed(long)).toBe('It reads your task. Your instructions stay out.');
        expect(handed(short, long, long)).toContain('Two more stay out.');
        expect(handed(short)).toBe('It reads your task and 1 file of instructions.');
        expect(handed()).toContain('no instructions for it');
        expect(says('read', harness, files, terminal)).toBe(
            'It reads your task and 2 files of instructions. One is too long.',
        );
        expect(says('read', harness, files, way('codex', 'codex'))).toBe(
            'It reads your task and 1 file of instructions.',
        );
        expect(says('read', harness, files, way('gemini', 'gemini'))).toContain('no instructions for it');
        expect(says('read', harness, files, way('command', 'unknown'))).toContain('your own program');
    });

    it('is only claimed once the files are read', () => {
        expect(says('read', harness, undefined, terminal)).toContain('is looking');
        expect(toFix(harness, undefined, terminal)).toEqual([]);
        expect(verdict(harness, undefined, terminal).tone).toBe('looking');
        const gone = { ...files, problem: 'gone' };
        expect(says('read', harness, gone, terminal)).toContain('can’t see');
        expect(verdict(harness, gone, terminal)).toEqual({ tone: 'unread', says: 'Its code can’t be read' });
    });

    it('says how much too long a file is', () => {
        expect(times(440_000, 40_000)).toBe('11 times');
        expect(times(60_000, 40_000)).toBe('1.5 times');
        // Barely over is still over.
        expect(times(40_001, 40_000)).toBe('1.1 times');
        const [long] = files.given.claude!;
        expect(tooLong(long, 'claude', 40_000)).toContain('CLAUDE.md is 1.5 times as long as it should be');
        expect(tooLong({ ...long, path: 'AGENTS.md' }, 'codex', 32_768)).toContain('never sees the rest');
        expect(tooLong(long, 'handed', 40_000)).toContain(
            '1.5 times as long as it may be, so the agent starts without',
        );
        // Many files that are fine by themselves can be too much together.
        expect(tooLong({ ...long, characters: 30_000 }, 'handed', 40_000)).toContain('doesn’t fit in with the others');
    });
});

describe('the four questions', () => {
    it('say what is to be fixed, and that an agent can start all the same', () => {
        const at = (one: Way, about = harness) => toFix(about, files, one).map((fix) => fix.stop);
        expect(at(terminal)).toEqual(['read']);
        expect(verdict(harness, files, page)).toEqual({ tone: 'fix', says: 'Ready, with 1 thing to fix' });
        expect(at(page, unchecked)).toEqual(['read', 'checks']);
        expect(verdict(unchecked, files, page).says).toBe('Ready, with 2 things to fix');
        expect(at(way('codex', 'codex'))).toEqual([]);
        expect(verdict(harness, files, way('codex', 'codex'))).toEqual({ tone: 'fine', says: 'Ready' });
    });

    it('each have an answer in one sentence', () => {
        const said = stops.map(({ key }) => says(key, harness, files, page));
        expect(said.slice(1)).toEqual([
            'It changes files in its own copy, and nothing else.',
            '1 place can’t change, whatever it is told.',
            '2 checks and 1 other agent look at its change, and then you.',
        ]);
        expect(says('checks', unchecked, files, page)).toBe('No check looks at its change. Only you do.');
    });

    it('name little before anyone asks for all of it', () => {
        const told = (stop: 'read' | 'do' | 'closed' | 'checks', one = page) =>
            lines(stop, harness, files, one).map(({ text }) => text);
        // What stays out isn't named as something it reads.
        expect(told('read')).toEqual([
            'Your task, with its ticket',
            'Your instructions: docs/style.md',
            '2 lessons from earlier runs',
        ]);
        expect(told('read', terminal)[1]).toBe('Your instructions: CLAUDE.md and docs/style.md');
        expect(told('do')).toEqual(['Its own copy of the code', 'No commands', 'No internet']);
        expect(told('closed')).toEqual(['The tests', '1 more is sensitive: a change there counts as riskier']);
        expect(told('checks')[0]).toBe('tests and lint');
    });

    it('call closed places what people call them', () => {
        expect(inWords(['tests/**', '.github/**', 'package.json', 'ops/**'])).toBe(
            'The tests, the GitHub workflows and the list of packages, for example',
        );
        expect(inWords(['src/Test/**'])).toBe('The tests');
        expect(inWords(['ops/**'])).toBeNull();
        expect(listed(['a', 'b', 'c', 'd', 'e'])).toBe('a, b, c and 2 more');
    });

    it('name each skill and command once', () => {
        expect(skills(files)).toEqual(['/db/reset', 'release', 'ship']);
    });
});

describe('the list of projects', () => {
    it('starts with those whose instructions are too long', () => {
        const projects = [
            { id: 1, name: 'none' },
            { id: 2, name: 'fine' },
            { id: 3, name: 'gone' },
            { id: 4, name: 'long' },
        ];
        const length = (project_id: number, said: Partial<Length>): Length => ({
            project_id,
            read: true,
            problem: null,
            longest: null,
            ...said,
        });
        const file = { path: 'CLAUDE.md', through: null, characters: 500, over: false, shorter: null };
        const lengths = [
            length(1, {}),
            length(2, { longest: file }),
            length(3, { problem: 'gone' }),
            length(4, { longest: { ...file, characters: 50_000, over: true } }),
        ];
        expect(byLength(projects, lengths).map(({ name }) => name)).toEqual(['long', 'fine', 'gone', 'none']);
    });
});

describe('a change to what agents are told', () => {
    it('says what each kind of file means', () => {
        expect(taught([{ path: 'CLAUDE.md', kind: 'instructions' }])).toHaveLength(1);
        expect(taught([{ path: '.mcp.json', kind: 'setup' }])[0]).toContain('start programs');
        expect(
            taught([
                { path: 'CLAUDE.md', kind: 'instructions' },
                { path: '.mcp.json', kind: 'setup' },
            ]),
        ).toHaveLength(2);
    });
});
