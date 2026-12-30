import { describe, expect, it } from 'vite-plus/test';

import { byLength, given, onASign, says, skills, stations, taught, times, tooLong, warns } from './story';
import type { Files, Harness, Length, Way, WayKey } from './types';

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
            { path: 'CLAUDE.md', through: null, characters: 60_000, over: true },
            { path: 'docs/style.md', through: 'CLAUDE.md', characters: 900, over: false },
        ],
        codex: [{ path: 'AGENTS.md', through: null, characters: 1200, over: false }],
        gemini: [],
    },
    limits: { claude: 40_000, codex: 32_768 },
};

const harness: Harness = {
    project: { id: 1, name: 'shop' },
    readable: true,
    ways: [],
    usual: 'page',
    lessons: { on: true, kept: 2 },
    services: 0,
    kept_in: { writable: [['**']], protected: ['tests/**'], max_changed_files: null, budget_cents: null },
    checked: { checks: ['tests', 'lint'], reviewers: ['security'], security: false },
    learned: { first: { passed: 3, of: 4 }, sent_back: 1, delivered: 3 },
};

const way = (key: WayKey, reads: Way['reads']): Way => ({ key, reads });
const page = way('page', 'nothing');
const terminal = way('terminal', 'claude');

describe('what an agent is told', () => {
    it('depends on how it starts', () => {
        expect(given(files, page)).toEqual([]);
        expect(given(files, terminal)).toHaveLength(2);
        expect(says('told', harness, files, page)).toBe(
            'It is told your task, and none of the project’s own instructions.',
        );
        expect(says('told', harness, files, terminal)).toBe(
            'It takes in 2 files before your task, and one is too long.',
        );
        expect(says('told', harness, files, way('codex', 'codex'))).toBe(
            'It takes in 1 file before your task, 1,200 characters in all.',
        );
        expect(says('told', harness, files, way('gemini', 'gemini'))).toContain('no instructions Gemini reads');
        expect(says('told', harness, files, way('command', 'unknown'))).toContain('your own program');
    });

    it('is only claimed once the files are read', () => {
        expect(says('told', harness, undefined, terminal)).toContain('is looking');
        expect(warns('told', harness, undefined, terminal)).toBe(false);
        expect(says('told', harness, { ...files, problem: 'gone' }, terminal)).toContain('can’t see');
    });

    it('says how much too long a file is', () => {
        expect(times(446_615, 40_000)).toBe('11 times');
        expect(times(60_000, 40_000)).toBe('1.5 times');
        expect([onASign(40_000), onASign(32_768)]).toEqual(['40k', '32k']);
        // Barely over is still over.
        expect(times(40_001, 40_000)).toBe('1.1 times');
        const [long] = files.given.claude!;
        expect(tooLong(long, 'claude', 40_000)).toContain('CLAUDE.md is 1.5 times the length');
        expect(tooLong({ ...long, path: 'AGENTS.md' }, 'codex', 32_768)).toContain('never sees the rest of AGENTS.md');
    });
});

describe('the road', () => {
    it('warns where something needs a look', () => {
        const warned = (one: Way, about = harness) =>
            stations.filter(({ key }) => warns(key, about, files, one)).map(({ key }) => key);
        expect(warned(terminal)).toEqual(['told']);
        expect(warned(page)).toEqual([]);
        expect(warned(page, { ...harness, checked: { checks: [], reviewers: [], security: false } })).toEqual([
            'checked',
        ]);
    });

    it('has a sentence for every station', () => {
        const said = stations.map(({ key }) => says(key, harness, files, page));
        expect(said.slice(1)).toEqual([
            'It can read and change files. It runs no commands and has no internet.',
            '1 path can’t change, whatever it is told.',
            '2 checks and 1 reviewing agent look at its change before you do.',
            '3 of 4 first attempts passed the checks.',
        ]);
    });

    it('names each skill and command once', () => {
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
        const file = { path: 'CLAUDE.md', through: null, characters: 500, over: false };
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
