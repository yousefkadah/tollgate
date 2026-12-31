import { describe, expect, it } from 'vite-plus/test';

import {
    type Claude,
    type OwnComputer,
    type Step,
    type Stopped,
    type Working,
    doesNow,
    heading,
    instructed,
    lookedFor,
    placeOf,
    soFar,
    stateOf,
    told,
    whyItStopped,
} from './words';

const agent = (steps: Step[] = [], more: Partial<Working> = {}): Working => ({
    run: 7,
    title: null,
    plans: false,
    since: '2026-12-28T10:00:00Z',
    steps,
    read: 0,
    changed: [],
    says: null,
    ...more,
});

const atWork = (by: 'page' | 'terminal', agents: Working[] = [], stopping = false): Claude['at_work'] => ({
    by,
    since: null,
    stopping,
    agents,
});

const stopped = (why: Stopped['why'], more: Partial<Stopped> = {}): Stopped => ({
    why,
    title: null,
    detail: null,
    said: null,
    changed: [],
    at: '2026-12-28T10:00:00Z',
    ...more,
});

const standing = (claude: Partial<Claude> | null = {}, more: Partial<OwnComputer> = {}): OwnComputer => ({
    command: './tollgate tollgate:claude 7',
    opened_at: null,
    waits_until: '2027-01-04T10:00:00Z',
    left_alone: !claude?.at_work,
    claude: claude && {
        may_start: true,
        why_not: null,
        in_terminal: false,
        at_work: null,
        stopped: null,
        notes: [],
        instructions: null,
        ...claude,
    },
    ...more,
});

const opened = { opened_at: '2026-12-28T10:00:00Z' };
const title = (at: OwnComputer, team = false) => heading(at, 'Sam', { team }).title;

describe('how a run stands with the Claude Code of whoever started it', () => {
    it('is their turn until someone is at work on it', () => {
        expect(stateOf(standing())).toBe('new');
        expect(stateOf(standing({ at_work: atWork('page') }, opened))).toBe('working');
        expect(stateOf(standing({ at_work: atWork('terminal') }, opened))).toBe('terminal');
        expect(stateOf(standing({}, opened))).toBe('left');
        // An older reason counts for nothing while it goes on.
        expect(stateOf(standing({ stopped: stopped('asked') }, opened))).toBe('stopped');
        expect(stateOf(standing({ stopped: stopped('asked'), at_work: atWork('page') }, opened))).toBe('working');
    });

    it('says what to do in the words that fit', () => {
        expect(title(standing())).toBe('Your turn: start Claude Code');
        expect(title(standing(), true)).toBe('Your turn: start your team');
        const terminal = { may_start: false, why_not: 'Other people have accounts on this Tollgate.' };
        expect(title(standing(terminal))).toBe('Your turn: open Claude Code');
        expect(title(standing({ in_terminal: true }))).toBe('Your turn: open Claude Code');
        expect(title(standing(terminal), true)).toBe('Your turn: run your team');
        expect(title(standing(null, { command: null }))).toBe('Waiting for Sam');
        expect(title(standing(null, { command: null, left_alone: false }))).toBe('At work on Sam’s computer');
        expect(title(standing({}, opened))).toBe('Claude Code isn’t open any more');
        expect(heading(standing({}, opened), 'Sam').text).toContain('Go on here');
        expect(heading(standing(terminal, opened), 'Sam').text).toContain('The same command');
        expect(heading(standing({ in_terminal: true }, opened), 'Sam').text).toContain('The same command');
        expect(title(standing({ stopped: stopped('signed_out') }))).toBe(
            'Claude Code isn’t signed in on this computer',
        );
    });

    it('says who is at work', () => {
        const by = (agents: Working[], stopping = false) =>
            title(standing({ at_work: atWork('page', agents, stopping) }));
        expect(by([])).toBe('Claude Code is starting');
        expect(by([agent()])).toBe('Claude Code is at work');
        expect(by([agent([], { plans: true })])).toBe('Claude Code plans who does what');
        expect(by([agent([], { title: 'The tests' })])).toBe('One agent is at work on “The tests”');
        expect(by([agent([], { title: 'The page' }), agent([], { title: 'The API' })])).toBe('2 agents are at work');
        expect(by([agent()], true)).toBe('Claude Code is stopping');
    });
});

describe('a run that only reports', () => {
    const says = (at: OwnComputer) => Object.values(heading(at, 'Sam', { reports: true })).join(' ');

    it('never speaks of a change, or of work that is kept', () => {
        const whys = ['asked', 'share', 'nothing_left', 'too_long', 'refused', 'nothing', 'failed', 'gone'] as const;
        const every = [
            standing(),
            standing({ in_terminal: true }),
            standing({}, opened),
            standing({ in_terminal: true }, opened),
            standing({ at_work: atWork('page', [agent()]) }, opened),
            standing({ at_work: atWork('page', [agent()], true) }, opened),
            standing({ at_work: atWork('terminal') }, opened),
            standing(null, { command: null }),
            standing(null, { command: null, left_alone: false }),
            ...whys.map((why) => standing({ stopped: stopped(why) }, opened)),
        ].map(says);
        for (const words of every) expect(words).not.toMatch(/ kept|hand the change|change comes|found nothing/);
        expect(new Set(every).size).toBe(every.length);
    });

    it('says where the report comes', () => {
        expect(says(standing({ at_work: atWork('page', [agent()]) }, opened))).toContain('Claude Code reads your code');
        expect(says(standing({ at_work: atWork('terminal') }, opened))).toContain('report comes here');
        expect(says(standing({ stopped: stopped('nothing') }, opened))).toContain('without a report');
    });
});

describe('what the project tells it', () => {
    const says = (files: string[], too_long: string[] = [], several = false) =>
        instructed(standing({ instructions: { files, too_long } }).claude!, several);

    it('is named before anyone starts it', () => {
        expect(says(['CLAUDE.md'])).toBe('It gets your project’s own instructions: CLAUDE.md.');
        expect(says(['CLAUDE.md', 'a.md', 'b.md'], [], true)).toBe(
            'Each of them gets your project’s own instructions: CLAUDE.md, a.md and b.md.',
        );
        expect(says(['CLAUDE.md', 'a.md', 'b.md', 'c.md'])).toContain('CLAUDE.md, a.md and 2 more.');
        expect(says([])).toBeNull();
        expect(instructed(standing().claude!, false)).toBeNull();
    });

    it('stays out where it is too long', () => {
        expect(says([], ['CLAUDE.md'])).toBe(
            'CLAUDE.md is too long to give, so it looks up there what the task needs.',
        );
        expect(says(['a.md'], ['CLAUDE.md', 'b.md'])).toBe(
            'It gets your project’s own instructions: a.md. CLAUDE.md and b.md are too long to give, so it looks up there what the task needs.',
        );
    });
});

describe('what Claude Code does', () => {
    const reads: Step = { does: 'reads', what: 'src/total.sh' };

    it('is its last step, with the name of the file', () => {
        expect(doesNow(agent())).toBe('Starting');
        expect(doesNow(agent([], { plans: true }))).toBe('Planning');
        expect(doesNow(agent([reads]))).toBe('Reads total.sh');
        expect(doesNow(agent([reads, { does: 'changes', what: 'src/total.sh' }]))).toBe('Changes total.sh');
        expect(doesNow(agent([{ does: 'searches', what: '(foo|bar)+' }]))).toBe('Looks through the code');
    });

    it('names what it looks for, unless that is everything', () => {
        const looks = (what: string, latest = true) => told({ does: 'searches', what }, latest);
        expect(looks('**/*')).toBe('Looks through the project');
        expect(looks('.*', false)).toBe('Looked through the project');
        expect(looks('coupon')).toBe('Looks for');
        expect(lookedFor('**/*.sh')).toBe('*.sh');
        expect(lookedFor('src/**/*.rs')).toBe('src/**/*.rs');
    });

    it('counts what it read and changed so far', () => {
        expect(soFar(agent())).toBeNull();
        expect(soFar(agent([], { read: 1 }))).toBe('Read 1 file');
        expect(soFar(agent([], { read: 12, changed: ['a', 'b'] }))).toBe('Read 12 files, changed 2');
        expect(soFar(agent([], { changed: ['a'] }))).toBe('Changed 1 file');
    });

    it('keeps the end of a long path, which tells more than its start', () => {
        expect(placeOf('README.md')).toEqual({ folder: '', name: 'README.md' });
        expect(placeOf('src/total.sh')).toEqual({ folder: 'src/', name: 'total.sh' });
        expect(placeOf('packages/server/src/http/handlers/runs/claude/start.rs')).toEqual({
            folder: '…/http/handlers/runs/claude/',
            name: 'start.rs',
        });
    });
});

describe('why it stopped', () => {
    it('says what became of it and what helps', () => {
        const whys: Stopped['why'][] = [
            'asked',
            'share',
            'nothing_left',
            'signed_out',
            'too_long',
            'refused',
            'nothing',
            'failed',
            'gone',
        ];
        for (const why of whys) {
            const said = whyItStopped(stopped(why));
            expect(said.title).not.toBe('');
            expect(said.text).not.toBe('');
        }
        expect(whyItStopped(stopped('signed_out')).text).toContain('/login');
    });

    it('names the agent of a team it is about, and gives the reason there is', () => {
        expect(whyItStopped(stopped('refused', { title: 'The page' })).title).toBe(
            'Your rules refuse what “The page” changed',
        );
        // It may be a file it had to leave alone, or too many of those it may change.
        expect(whyItStopped(stopped('refused')).text).toContain('Files your rules keep from it');
        const reason = 'You let agents use 80% of your week, and 81% is used.';
        expect(whyItStopped(stopped('share', { detail: reason })).text).toBe(reason);
        expect(whyItStopped(stopped('nothing', { said: 'Which page do you mean?' })).title).toBe(
            'Claude Code has a question, or found nothing to change',
        );
    });
});
