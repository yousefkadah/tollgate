import { describe, expect, it } from 'vite-plus/test';

import type { AgentRun } from '../../types';
import { castOf } from './cast';
import { PART_STEPS, TEAM_STEPS, event, fiveParts, part, partOf, stepsTo, team, told } from './madeUp';
import { taleOf } from './moments';
import { type Look, type Stand, figuresOf, looksOf, standsOf, underWay } from './road';
import { messagesOf } from './talk';
import { goesWell, whatIfs } from './whatif';
import { looksAt, players, saidBy, standsIn, stories } from './example';

type Given = Parameters<typeof told>[0];

const names = (given: Given = {}) => {
    const record = told(given);
    return figuresOf(record, castOf(record)).map(({ name }) => name);
};

const readers = [
    { does: 'review' as const, name: 'bugs', agent: 'codex' },
    { does: 'review' as const, name: 'speed', agent: 'claude-code' },
];

/** A team’s task, as far as `here`. */
const byTeam = (here: string, state: 'current' | 'done' | 'failed' = 'current', more: NonNullable<Given> = {}) => {
    const reached = TEAM_STEPS.indexOf(here);
    const made = reached > TEAM_STEPS.indexOf('agent');
    const parts = fiveParts(made ? ['done', 'done', 'done', 'done'] : []).map((one) => ({
        ...one,
        said: made ? `${one.title} said this.` : null,
    }));
    return told({
        ...more,
        run: { team: true, tests_first: true, ...more.run },
        steps: stepsTo(here, state, TEAM_STEPS),
        rules: { readers, ...more.rules },
        more: {
            team: team(reached > 1 || state === 'done' ? parts : null, { joined_steps: made ? 3 : 0 }),
            ...more.more,
        },
    });
};

const playedTo = (record: ReturnType<typeof told>, index?: number) => {
    const cast = castOf(record);
    const tale = taleOf(record, cast);
    const figures = figuresOf(record, cast);
    const stands = standsOf(figures, cast, tale.moments);
    const at = index ?? tale.here;
    return { cast, tale, figures, stands, at, truck: stands[at].at(-1)! };
};

const says = (record: ReturnType<typeof told>, index?: number) => {
    const { cast, tale, at } = playedTo(record, index);
    return messagesOf(record, cast, tale, at);
};

const report = (passed: boolean) =>
    ({
        checks: [
            { name: 'npm test', passed, duration_ms: 1000 },
            { name: 'lint', passed: true, duration_ms: 1000 },
        ],
    }) as unknown as AgentRun['report'];

describe('who stands at a task’s road', () => {
    it('is only who works on it', () => {
        expect(names()).toEqual(['Coder', 'Tollgate', 'You']);
        expect(names({ rules: { readers } })).toEqual(['Coder', 'Tollgate', '2 checkers', 'You']);
        const record = byTeam('scope');
        expect(figuresOf(record, castOf(record)).map(({ name }) => name)).toEqual([
            'Planner',
            'Tester',
            '3 coders',
            'Tollgate',
            '2 checkers',
            'You',
        ]);
    });

    it('says what they are there for', () => {
        expect(names({ run: { mode: 'analyze' }, steps: stepsTo('agent', 'current', PART_STEPS) })[0]).toBe('Reader');
        expect(names({ run: { shortens: 'CLAUDE.md' } })[0]).toBe('Writer');
        expect(names({ more: { mayDecide: false } }).at(-1)).toBe('A person');
        const other = { requester: { name: 'Sam Reed', you: false } };
        expect(names({ run: { mode: 'assist' }, more: other }).at(-1)).toBe('Sam');
        const own = { run: { team_run_id: 3 }, steps: stepsTo('agent', 'current', PART_STEPS) };
        expect(names({ ...own, more: { part: partOf() } })).toEqual(['Coder', 'Tollgate', 'The team']);
        expect(names({ ...own, more: { part: partOf({ tests: true }) } })[0]).toBe('Tester');
    });

    it('doesn’t count agents before there is a plan', () => {
        const record = byTeam('plan');
        expect(figuresOf(record, castOf(record)).map(({ name }) => name)).toEqual([
            'Planner',
            'Coders',
            'Tollgate',
            '2 checkers',
            'You',
        ]);
    });
});

describe('the truck', () => {
    it('goes from each to the next, and never leaves the road', () => {
        const { stands, tale } = playedTo(byTeam('merged', 'done'));
        const places = stands.map((way) => way.at(-1)!.x);
        expect(places).toEqual([...places].sort((a, b) => a - b));
        expect(places.every((x) => x > 0 && x <= 1)).toBe(true);
        expect(stands).toHaveLength(tale.moments.length);
    });

    it('carries the parts of agents that work at the same time as one load', () => {
        const { stands, tale } = playedTo(byTeam('scope'));
        const two = tale.moments.findIndex(({ key }) => key === 'crew:1');
        expect(stands[two]).toHaveLength(1);
        expect(stands[two][0]).toMatchObject({ at: 'coder', tag: '2 parts' });
        expect(stands[two + 1].map(({ tag }) => tag)).toEqual(['2 parts', 'The change so far']);
    });

    it('stays with whoever turned it back', () => {
        const refused = playedTo(told({ run: { status: 'rejected' }, steps: stepsTo('scope', 'failed') }));
        expect(refused.truck).toMatchObject({ at: 'tollgate', tag: 'Refused', tone: 'bad' });
        const declined = playedTo(told({ run: { status: 'declined' }, steps: stepsTo('approved', 'failed') }));
        expect(declined.truck).toMatchObject({ at: 'person', tag: 'Declined', tone: 'bad' });
    });

    it('goes back to whoever goes on, when somebody sends the change back', () => {
        const sent = playedTo(told({ run: { status: 'sent_back' }, steps: stepsTo('approved', 'failed') }));
        expect(sent.truck).toMatchObject({ at: 'coder', tone: 'you' });
    });

    it('drives every story on a road where all of its places are', () => {
        const again = { rules: { retries_checks: true } };
        for (const record of [told(again), byTeam('agent', 'current', again)]) {
            const cast = castOf(record);
            const well = goesWell(record, cast);
            for (const story of [...whatIfs(record, cast), ...(well ? [well] : [])]) {
                const figures = figuresOf(record, story.cast);
                const stands = standsOf(figures, story.cast, story.moments, story.start);
                const ends = stands.at(-1)!.at(-1)!;
                expect(
                    stands.flat().every(({ x, tag }) => x > 0 && x <= 1 && tag !== ''),
                    story.key,
                ).toBe(true);
                if (story.key === 'protected' || story.key === 'beside') expect(ends.at).toBe('tollgate');
                if (story.key === 'late') expect(ends).toMatchObject({ at: 'person', tone: 'bad' });
                if (story.key === 'wrong') expect(ends.at).toBe('coder');
            }
        }
    });
});

describe('how everyone stands', () => {
    const looks = (record: ReturnType<typeof told>, waits: 'plan' | 'gate' | null = null) => {
        const { figures, stands, at } = playedTo(record);
        return looksOf(figures, stands, at, {}, waits);
    };

    it('is done before the truck and not yet after it', () => {
        expect(looks(told())).toEqual({ coder: 'on', tollgate: 'ahead', person: 'ahead' });
        const waits = told({ run: { status: 'awaiting_approval' }, steps: stepsTo('approved', 'current') });
        expect(looks(waits, 'gate')).toEqual({ coder: 'ok', tollgate: 'ok', person: 'you' });
        expect(looks(told({ steps: stepsTo('verified', 'current') }))).toMatchObject({
            coder: 'ok',
            tollgate: 'on',
            person: 'ahead',
        });
        expect(looks(told({ run: { status: 'delivered' }, steps: stepsTo('merged', 'done') }))).toEqual({
            coder: 'ok',
            tollgate: 'ok',
            person: 'ok',
        });
    });

    it('shows who refused, and who didn’t get there', () => {
        const refused = told({ run: { status: 'rejected' }, steps: stepsTo('scope', 'failed') });
        expect(looks(refused)).toEqual({ coder: 'ok', tollgate: 'bad', person: 'ahead' });
    });
});

describe('what each one told the next', () => {
    it('begins with the task, and has the newest first', () => {
        const all = says(byTeam('scope'));
        expect(all.at(-1)).toMatchObject({ from: 'You', to: 'Planner', says: 'Fix the month report', own: true });
        expect(all[0]).toMatchObject({ from: 'Coder “docs”', to: 'Tollgate', says: 'docs said this.', own: true });
        expect(all.find(({ by }) => by === 'tests')).toMatchObject({ from: 'Tester', to: '3 coders' });
    });

    it('tells of an earlier moment only what was said by then', () => {
        const record = byTeam('scope');
        const { tale } = playedTo(record);
        const at = (key: string) => tale.moments.findIndex((moment) => moment.key === key);
        expect(says(record, 0).map(({ key }) => key)).toEqual(['task']);
        expect(says(record, at('crew:0')).map(({ by }) => by)).toEqual(['lead', 'person']);
        expect(says(record, at('crew:1')).map(({ by }) => by)).toEqual(['tests', 'lead', 'person']);
    });

    it('has the checks’ word for it, not the agent’s', () => {
        const passed = told({ run: { report: report(true) }, steps: stepsTo('approved', 'current') });
        expect(says(passed)[0]).toMatchObject({ from: 'Tollgate', to: 'You' });
        expect(says(passed)[0].says).toContain('All 2 checks passed');
        const failed = told({ run: { status: 'failed', report: report(false) }, steps: stepsTo('verified', 'failed') });
        expect(says(failed)[0]).toMatchObject({ from: 'Tollgate', bad: true });
        expect(says(failed)[0].says).toContain('“npm test” failed');
    });

    it('says which rule was broken', () => {
        const refused = told({
            run: { status: 'rejected', violations: ['tests/month.js is protected', 'a', 'b'] },
            steps: stepsTo('scope', 'failed'),
        });
        expect(says(refused)[0].says).toContain('tests/month.js is protected');
        expect(says(refused)[0].says).toContain('And 1 more');
    });

    it('has a checker’s worst finding in its own words', () => {
        const finding = (severity: string, message: string) => ({ severity, message, path: 'src/month.js', line: 4 });
        const record = told({
            run: {
                status: 'awaiting_approval',
                review: {
                    risk: {
                        reviews: [
                            {
                                reviewer: 'bugs',
                                findings: [finding('low', 'A word is wrong.'), finding('high', 'February is wrong.')],
                                failure: null,
                                hash: '',
                            },
                        ],
                    },
                } as unknown as AgentRun['review'],
            },
            steps: stepsTo('approved', 'current'),
            rules: { readers: readers.slice(0, 1) },
            more: { events: [event('reviewed', { reviewer: 'bugs', findings: 2 })] },
        });
        const [newest] = says(record);
        expect(newest).toMatchObject({ from: 'Checker', to: 'You', own: true, bad: true });
        expect(newest.says).toMatch(/^February is wrong\. \(src\/month\.js:4\)/);
        expect(newest.says).toContain('And 1 more finding.');
    });

    it('hears nothing wrong only from a checker that answered', () => {
        const given = (payload: object) =>
            told({
                run: { status: 'awaiting_approval' },
                steps: stepsTo('approved', 'current'),
                rules: { readers: readers.slice(0, 1) },
                more: { events: [event('reviewed', { reviewer: 'bugs', ...payload })] },
            });
        expect(says(given({ findings: 0 }))[0].says).toBe('Found nothing wrong.');
        expect(says(given({ no_verdict: 'It ran out of time.' }))[0]).toMatchObject({
            says: 'No answer. It ran out of time.',
            bad: true,
        });
        expect(says(given({ findings: 2 }))[0]).toMatchObject({ says: '2 findings.', bad: true });
    });

    it('has the person’s own words when a change goes back', () => {
        const sent = told({
            run: { status: 'sent_back' },
            steps: stepsTo('approved', 'failed'),
            more: { events: [event('sent_back', { notes: 'Fix February too.' })], next: { id: 8, number: 2 } },
        });
        expect(says(sent)[0]).toMatchObject({
            from: 'You',
            to: 'Coder',
            says: 'Fix February too.',
            own: true,
            link: { href: '/runs/8', says: 'See attempt 2' },
        });
        const next = told({ run: { attempt: 2, notes: 'Fix February too.' } });
        expect(says(next).map(({ says: words }) => words)).toEqual(['Fix February too.', 'Fix the month report']);
    });

    it('gives somebody else’s task and yes their name', () => {
        const record = told({
            run: { status: 'delivered' },
            steps: stepsTo('merged', 'done'),
            more: { approvers: ['Kim', 'you'], requester: { name: 'Sam', you: false }, mayDecide: false },
        });
        const all = says(record);
        expect(all.at(-1)!.from).toBe('Sam');
        expect(all.find(({ key }) => key === 'yes')).toMatchObject({ from: 'Kim and you', to: 'Tollgate' });
        expect(all[0]).toMatchObject({ from: 'Tollgate', to: 'GitHub' });
    });

    it('doesn’t put words in an agent’s mouth', () => {
        const quiet = told({
            run: { team: true },
            steps: stepsTo('scope', 'current'),
            more: { team: team([part('api', 1, { state: 'done', files: 2 })], { led: false, joined_steps: 1 }) },
        });
        expect(says(quiet)[0]).toMatchObject({ says: '2 files changed.', own: false });
    });
});

describe('a truck that is still under way', () => {
    const figures = figuresOf(byTeam('approved'), castOf(byTeam('approved')));
    const all = (look: Look) => Object.fromEntries(figures.map(({ key }) => [key, look]));
    const at = (key: string, more: Partial<Stand> = {}): Stand => ({
        x: (figures.findIndex((figure) => figure.key === key) + 0.5) / figures.length,
        at: key as Stand['at'],
        tag: 'The change',
        ...more,
    });

    it('has nobody further on who is done, or waited for', () => {
        const looks = { ...all('ok'), person: 'you' as const };
        expect(underWay(looks, figures, at('tollgate'))).toEqual({
            lead: 'ok',
            tests: 'ok',
            coder: 'ok',
            tollgate: 'on',
            checker: 'ahead',
            person: 'ahead',
        });
        expect(underWay(looks, figures, at('person', { tone: 'you' }))).toMatchObject({ checker: 'ok', person: 'you' });
    });

    it('has nobody at work on the way back before it gets there', () => {
        const looks = { ...all('ahead'), lead: 'ok' as const, tests: 'on' as const };
        expect(underWay(looks, figures, at('person', { tone: 'you' }))).toMatchObject({
            lead: 'ok',
            tests: 'ahead',
            person: 'you',
        });
    });
});

describe('the made-up example', () => {
    it('has the same people as a real team’s task, in the same order', () => {
        const record = byTeam('scope', 'current', { rules: { readers: readers.slice(0, 1) } });
        expect(players.map(({ key }) => key)).toEqual(figuresOf(record, castOf(record)).map(({ key }) => key));
    });

    it('takes a mistake the way a real change takes that is sent back', () => {
        const record = byTeam('approved');
        const back = whatIfs(record, castOf(record)).find(({ key }) => key === 'back')!;
        const figures = figuresOf(record, back.cast);
        const real = standsOf(figures, back.cast, back.moments, back.start)
            .flat()
            .flatMap(({ at }) => (at === null ? [] : [at]));
        const made = stories.mistake.beats.slice(5).map(({ at }) => at);
        // The checkers read every new change too. The real story passes over them.
        expect(made.filter((at) => at !== 'checker')).toEqual(
            ['person', ...real].filter((at, index, all) => at !== all[index - 1]),
        );
        // A checker’s finding goes to a person, never straight back to an agent.
        expect(stories.mistake.beats.every(({ at, by }) => by !== 'checker' || at === 'person')).toBe(true);
    });

    it('says who told whom at every step', () => {
        for (const key of ['well', 'mistake'] as const) {
            const { beats } = stories[key];
            expect(standsIn(key)).toHaveLength(beats.length);
            expect(saidBy(key, beats.length - 1)).toHaveLength(beats.length);
            expect(looksAt(key, beats.length - 1)).toMatchObject({ person: 'you', checker: 'ok', lead: 'ok' });
        }
        expect(looksAt('mistake', 5)).toMatchObject({ person: 'bad' });
        expect(looksAt('mistake', 6)).toMatchObject({ tests: 'you', tollgate: 'ahead', checker: 'ahead' });
    });
});
