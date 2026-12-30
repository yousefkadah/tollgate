import { describe, expect, it } from 'vite-plus/test';

import type { Told } from '../map/story';
import type { Claude, Step, Working } from '../ownComputer/words';
import type { RunProof } from '../proof/words';
import type { RunSecurity } from '../security/types';
import type { AgentRun } from '../../types';
import { type Cast, cardOf, castOf, everyone } from './cast';
import { PART_STEPS, TEAM_STEPS, event, fiveParts, part, partOf, stepsTo, team, told } from './madeUp';

const keys = (cast: Cast) => everyone(cast).map((member) => member.key);
const states = (cast: Cast) => Object.fromEntries(everyone(cast).map(({ key, state }) => [key, state]));
const readers = [
    { does: 'review' as const, name: 'style', agent: 'codex' },
    { does: 'review' as const, name: 'speed', agent: 'gemini' },
    { does: 'security' as const, name: null, agent: 'claude-code' },
    { does: 'guide' as const, name: null, agent: 'claude-code' },
];
const lists = {
    topics: [{ key: 'login', name: 'Login', told: true, found: [], points: [] }],
    check: null,
    wanted: true,
};
const security = lists as unknown as RunSecurity;
const proof = (more: Partial<RunProof>): RunProof => ({
    stands: null,
    another: null,
    reads_like_a_bug: true,
    command: null,
    making: null,
    ...more,
});

/** What a proof came to. */
const stood = (verdict: 'gone' | 'still_there' | 'not_shown' | null, more = {}) =>
    proof({ stands: { by: 'claude-code-local', verdict, no_proof: null, trouble: null, ...more } as never });

const card = (cast: Cast, key: string, record = told()) =>
    cardOf(
        everyone(cast).find((one) => one.key === key)!,
        record,
        cast,
    );
/** What a card says under `label`: the paths first, then the words. */
const row = (cast: Cast, key: string, label: string, record = told()) => {
    const found = card(cast, key, record).rows.find((one) => one.label === label);
    return found && [...found.paths, ...found.items].join(' ');
};

describe('who takes part in a task', () => {
    it('is one agent when nobody else was asked', () => {
        const cast = castOf(told());
        expect(keys(cast)).toEqual(['agent']);
        expect(cast.crews[0][0]).toMatchObject({ role: 'coder', name: 'Claude Code', agent: 'claude-code' });
    });

    it('is everyone of a team, and those who work at the same time are one crew', () => {
        const cast = castOf(told({ run: { team: true, tests_first: true }, more: { team: team(fiveParts()) } }));
        expect(cast.lead?.role).toBe('lead');
        expect(cast.crews.map((crew) => crew.map((member) => member.name))).toEqual([
            ['Test writer'],
            ['api', 'screens'],
            ['docs'],
        ]);
        expect(cast.crews[0][0].role).toBe('tests');
    });

    it('is a test writer and a coder without a lead, when nobody plans', () => {
        const two = [part('The tests', 1, { tests: true }), part('The code', 2)];
        const cast = castOf(told({ run: { tests_first: true }, more: { team: team(two, { led: false }) } }));
        expect(keys(cast)).toEqual(['part:0', 'part:1']);
    });

    it('is only the lead until there is a plan', () => {
        expect(keys(castOf(told({ run: { team: true }, more: { team: team(null) } })))).toEqual(['lead']);
    });

    it('is also whoever the rules have read the change', () => {
        const cast = castOf(told({ rules: { readers }, more: { security } }));
        expect(cast.readers.map(({ key, role, agent }) => [key, role, agent])).toEqual([
            ['reader:style', 'reviewer', 'codex'],
            ['reader:speed', 'reviewer', 'gemini'],
            ['security', 'security', 'claude-code'],
            ['guide', 'guide', 'claude-code'],
        ]);
        expect(cast.readers.map(({ name }) => name)).toEqual(['Style', 'Speed', 'Security check', 'Guide writer']);
    });

    it('has no security check when the change is about no list', () => {
        expect(keys(castOf(told({ rules: { readers } })))).not.toContain('security');
    });

    it('has nobody read what is never approved', () => {
        for (const run of [{ mode: 'analyze' }, { mode: 'assist' }, { team_run_id: 3 }] as const) {
            expect(castOf(told({ run, rules: { readers }, more: { security } })).readers).toEqual([]);
        }
    });

    it('has those a person asked themselves, though no rule does', () => {
        const checked = { ...lists, wanted: false, check: { by: 'claude-code-local', why_not: null } };
        const cast = castOf(
            told({
                more: {
                    security: checked as unknown as RunSecurity,
                    guide: { by: 'claude-code-local', at: null, guide: null, why_not: 'No answer.', command: null },
                    proof: proof({ making: { doing: 'writing', again: false, seconds: 3 } }),
                },
            }),
        );
        expect(states(cast)).toMatchObject({ security: 'done', guide: 'nothing', proof: 'working' });
    });

    it('has no proof writer because a proof could be made', () => {
        expect(keys(castOf(told({ more: { proof: proof({ command: 'tollgate:proof 7' }) } })))).toEqual(['agent']);
    });
});

describe('how they stand', () => {
    it('is what the run says of the one agent', () => {
        const agent = (record: Parameters<typeof told>[0]) => states(castOf(told(record))).agent;
        expect(agent({ run: { status: 'queued' }, steps: stepsTo('sealed', 'current') })).toBe('ahead');
        expect(agent({})).toBe('working');
        expect(agent({ more: { ownComputer: { yours: true, opened: false } } })).toBe('waiting');
        expect(agent({ steps: stepsTo('verified', 'current') })).toBe('done');
        expect(agent({ run: { status: 'failed' }, steps: stepsTo('agent', 'failed') })).toBe('failed');
        expect(agent({ run: { status: 'stopped' }, steps: stepsTo('agent', 'failed') })).toBe('stopped');
    });

    it('is at work for a team only while its person has Claude Code at it', () => {
        const parts = fiveParts(['done', 'working', 'working']);
        const at = (opened: boolean) =>
            castOf(
                told({
                    run: { team: true, agent: 'claude-code-local' },
                    steps: stepsTo('agent', 'current', TEAM_STEPS),
                    more: { team: team(parts), ownComputer: { yours: true, opened } },
                }),
            );
        expect(Object.values(states(at(true)))).toEqual(['done', 'done', 'working', 'working', 'ahead']);
        expect(Object.values(states(at(false)))).toEqual(['done', 'done', 'waiting', 'waiting', 'ahead']);
    });

    it('is what the plan says of each part, and the lead is done once there is one', () => {
        const parts = fiveParts(['kept', 'done', 'working']);
        const cast = castOf(
            told({
                run: { team: true, tests_first: true },
                steps: stepsTo('agent', 'current', TEAM_STEPS),
                more: { team: team(parts) },
            }),
        );
        expect(Object.values(states(cast))).toEqual(['done', 'kept', 'done', 'working', 'ahead']);
        const planning = told({
            run: { team: true },
            steps: stepsTo('plan', 'current', TEAM_STEPS),
            more: { team: team(null) },
        });
        expect(states(castOf(planning)).lead).toBe('working');
        const unplanned = { ...planning, team: team(null, { failure: 'It named no paths.' }) };
        expect(castOf(unplanned).lead).toMatchObject({ state: 'nothing', why: 'It named no paths.' });
        // The plan that a person wrote in its place isn't its work.
        const written = { ...planning, team: team(fiveParts(), { failure: 'It named no paths.', changed: true }) };
        expect(castOf(written).lead).toMatchObject({ state: 'nothing', why: 'It named no paths.' });
        expect(card(castOf(written), 'lead', written).says).toBe('Gave no plan');
        expect(row(castOf(written), 'lead', 'Why', written)).toBe('It named no paths.');
        expect(row(castOf(written), 'lead', 'Handed over', written)).toBeUndefined();
    });

    it('is one reader after the other, with what the journal says of each', () => {
        const reading = {
            steps: stepsTo('approved', 'current'),
            rules: { readers },
            more: {
                security,
                events: [event('reviewed', { reviewer: 'style', agent: 'codex', findings: 2, duration_ms: 61000 })],
            },
        };
        const cast = castOf(told(reading));
        expect(states(cast)).toMatchObject({
            'reader:style': 'done',
            'reader:speed': 'working',
            security: 'waiting',
            guide: 'waiting',
        });
        expect(cast.readers[0]).toMatchObject({ found: 2, took: 61000 });
        const silent = event('reviewed', { reviewer: 'style', findings: 0, no_verdict: 'it timed out' });
        const none = castOf(told({ ...reading, more: { events: [silent] } }));
        expect(none.readers[0]).toMatchObject({ state: 'nothing', why: 'it timed out' });
    });

    it('is ahead for readers the change never got to', () => {
        const cast = castOf(
            told({ run: { status: 'rejected' }, steps: stepsTo('scope', 'failed'), rules: { readers } }),
        );
        expect(states(cast)['reader:style']).toBe('ahead');
    });
});

describe('what a card says', () => {
    const record = told({
        run: { team: true, tests_first: true },
        rules: { readers },
        more: {
            team: team(fiveParts()),
            security,
            proof: proof({ making: { doing: 'writing', again: false, seconds: 1 } }),
        },
    });
    const cast = castOf(record);
    const says = (key: string, label: string) => row(cast, key, label, record);

    it('is that only those who write may change anything, and what', () => {
        for (const key of ['lead', 'reader:style', 'security', 'guide', 'proof']) {
            expect(says(key, 'May change'), key).toMatch(/^Nothing/);
        }
        expect(says('part:1', 'May change')).toBe('api/** None of the tests, and none that your rules protect.');
        expect(says('part:0', 'May change')).toBe('tests/** Nothing but tests.');
    });

    it('names what an agent never sees', () => {
        expect(says('proof', 'Never sees')).toMatch(/change/);
        expect(says('part:0', 'Never sees')).toMatch(/code/);
        expect(says('part:1', 'Never sees')).toMatch(/screens/);
        expect(says('reader:style', 'Never sees')).toMatch(/other/);
        // Nobody works beside the last one, so there is nothing to keep from it.
        expect(says('part:3', 'Never sees')).toBeUndefined();
    });

    it('says what came with the task', () => {
        const halfway = told({ more: { team: team(fiveParts(['done', 'working', 'working', 'later'])) } });
        const got = (key: string, label: string) => row(castOf(halfway), key, label, halfway);
        expect(got('part:0', 'Got')).toMatch(/code as it was/);
        expect(got('part:1', 'Got')).toMatch(/tests, locked/);
        expect(got('part:1', 'Got')).not.toMatch(/agents before/);
        // Nobody has given anything yet to an agent whose turn is still to come.
        expect(got('part:3', 'Gets')).toMatch(/agents before/);
        expect(got('part:3', 'Got')).toBeUndefined();
        const again = told({ run: { attempt: 2, notes: 'Think of February', failed_checks: 'tests: 1 failed' } });
        expect(row(castOf(again), 'agent', 'Got', again)).toMatch(/notes/);
        expect(row(castOf(again), 'agent', 'Got', again)).toMatch(/failed/);
    });

    it('claims no sandbox for an agent on somebody’s own computer', () => {
        const where = (agent: string) => {
            const one = told({ run: { agent } });
            return row(castOf(one), 'agent', 'Where', one);
        };
        expect(where('claude-code')).toMatch(/sandbox/);
        expect(where('claude-code-local')).toMatch(/own computer/);
        expect(where('claude-code-local')).toMatch(/rebuil/);
    });

    it('says what was handed over once it was, and why nothing was', () => {
        expect(says('part:1', 'Handed over')).toBeUndefined();
        const done = told({
            run: { changes: [{ path: 'a', kind: 'modified' }] as never },
            steps: stepsTo('verified', 'current'),
        });
        expect(row(castOf(done), 'agent', 'Handed over', done)).toMatch(/1 file/);
        const silent = told({
            steps: stepsTo('approved', 'current'),
            rules: { readers },
            more: { events: [event('reviewed', { reviewer: 'style', no_verdict: 'it timed out' })] },
        });
        expect(row(castOf(silent), 'reader:style', 'Why', silent)).toMatch(/it timed out/);
    });

    it('counts how long somebody works only while they do', () => {
        const at = new Date(Date.now() - 5 * 60_000).toISOString();
        const shows = (until: string | null) => {
            const shared = told({ more: { team: team([part('api', 1, { state: 'done', since: at, until })]) } });
            const [member] = everyone(castOf(shared)).filter((one) => one.key === 'part:0');
            // As the road shows them while it goes back to when they worked.
            return cardOf({ ...member, state: 'working', took: null }, shared, castOf(shared)).says;
        };
        expect(shows(null)).toMatch(/^At work for 5/);
        expect(shows(at)).toBe('At work');
    });

    it('says that an analysis changes nothing', () => {
        const reads = told({ run: { mode: 'analyze' } });
        expect(row(castOf(reads), 'agent', 'May change', reads)).toMatch(/^Nothing/);
    });

    it('says “not yet” only while the task goes on', () => {
        const one = (state: 'current' | 'failed') => {
            const record = told({ steps: stepsTo('scope', state), rules: { readers } });
            return card(castOf(record), 'reader:style', record).says;
        };
        expect(one('current')).toBe('Not yet');
        expect(one('failed')).toBe('Not reached');
    });
});

describe('what the one agent may change', () => {
    const may = (record: ReturnType<typeof told>) => row(castOf(record), 'agent', 'May change', record);

    it('is everything the rules don’t protect, where no level names paths', () => {
        expect(may(told())).toBe('Everything but the files your rules protect.');
        expect(may(told({ rules: { max_changed_files: 20 } }))).toMatch(/protect\. At most 20 files\.$/);
    });

    it('is what the rules name, and no more than every level allows', () => {
        expect(may(told({ rules: { writable: [['src/**', 'docs/**']] } }))).toMatch(/^src\/\*\* docs\/\*\* None/);
        const both = may(told({ rules: { writable: [['src/**'], ['src/api/**', 'lib/**']] } }));
        expect(both).toMatch(/^src\/api\/\*\* lib\/\*\*/);
        expect(both).toMatch(/every level/);
        expect(both).not.toMatch(/Everything/);
    });

    it('is nothing where no level names any, and unknown once the rules can’t be read', () => {
        expect(may(told({ rules: { writable: null } }))).toMatch(/^Nothing/);
        expect(may(told({ more: { loopRules: null } }))).toMatch(/can’t be read/);
    });

    it('names a few of many paths, and counts the others', () => {
        const many = Array.from({ length: 12 }, (_, index) => `src/${index}/**`);
        const said = may(told({ rules: { writable: [many] } }))!;
        expect(said).toContain('src/0/**');
        expect(said).not.toContain('src/11/**');
        expect(said).toMatch(/and \d more/);
    });
});

describe('the card of one agent of a team on its own page', () => {
    const own = (more = {}) =>
        told({
            run: { team_run_id: 3 },
            steps: stepsTo('agent', 'current', PART_STEPS),
            rules: { writable: [['**/tests/**', '**/*.test.*']] },
            more: { part: partOf(more) },
        });
    const shows = (record: ReturnType<typeof told>) => {
        const cast = castOf(record);
        return { ...card(cast, 'agent', record), at: (label: string) => row(cast, 'agent', label, record) };
    };

    it('is about its part, not about the whole task', () => {
        const coder = shows({ ...own(), loopRules: { ...told().loopRules!, writable: [['src/**'], ['api/**']] } });
        expect(coder.does).toBe('Does its part of the task');
        expect(coder.at('Got')).toMatch(/whole task, and its own part/);
        expect(coder.at('Got')).not.toMatch(/tests/);
        expect(coder.at('May change')).toMatch(/^api\/\*\*/);
        expect(coder.at('May change')).not.toMatch(/Everything/);
    });

    it('says that the tests are locked for whoever writes the code beside a test writer', () => {
        expect(shows(own({ tested: true })).at('Got')).toMatch(/tests, locked/);
        expect(shows(own({ tested: true })).at('May change')).toMatch(/None of the tests/);
    });

    it('is a test writer’s when it writes the tests', () => {
        const writer = shows(own({ tests: true, tested: true, title: 'The tests', paths: null }));
        expect(writer.does).toBe('Writes the tests before there is any code');
        expect(writer.at('Never sees')).toMatch(/code/);
        expect(writer.at('May change')).toMatch(/Nothing but tests/);
        expect(writer.at('Got')).not.toMatch(/locked/);
    });
});

describe('a card about a proof', () => {
    const says = (label: string, kind: Parameters<typeof stood>[0], more = {}) => {
        const record = told({ steps: stepsTo('approved', 'current'), more: { proof: stood(kind, more) } });
        return row(castOf(record), 'proof', label, record);
    };

    it('says what came of it, and no more', () => {
        expect(says('Handed over', 'gone')).toBe('The bug is gone.');
        // Steps that didn't show the bug aren't steps that show it.
        expect(says('Handed over', 'not_shown')).toBe('The steps didn’t show the bug.');
        expect(says('Why', null, { no_proof: 'it was no bug' })).toMatch(/it was no bug/);
    });

    it('is no answer about the change that a reviewer could have seen', () => {
        const record = told({ rules: { readers: readers.slice(0, 1) }, more: { proof: stood('gone') } });
        expect(row(castOf(record), 'reader:style', 'Never sees', record)).toBeUndefined();
    });
});

describe('what an agent on its person’s computer does this moment', () => {
    const working = (run: number, more: Partial<Working>): Working => ({
        run,
        title: null,
        plans: false,
        since: '2026-12-28T10:00:00Z',
        steps: [],
        read: 0,
        changed: [],
        says: null,
        ...more,
    });
    const atWork = (agents: Working[], more: Partial<Told>, given: Parameters<typeof told>[0] = {}) => {
        const claude: Claude = {
            may_start: true,
            why_not: null,
            in_terminal: false,
            at_work: { by: 'page', since: null, stopping: false, agents },
            stopped: null,
            notes: [],
            instructions: null,
        };
        return told({ ...given, more: { ...more, ownComputer: { yours: true, opened: true, claude } } });
    };

    it('is on the card of the one agent', () => {
        const steps: Step[] = [{ does: 'changes', what: 'src/total.sh' }];
        const record = atWork([working(7, { steps, read: 3, changed: ['src/total.sh'] })], {});
        expect(row(castOf(record), 'agent', 'Now', record)).toBe('Changes total.sh');
        expect(row(castOf(record), 'agent', 'So far', record)).toBe('Read 3 files, changed 1');
        expect(row(castOf(told()), 'agent', 'Now')).toBeUndefined();
    });

    it('is on the card of the agent it is about, when several work', () => {
        const parts = [part('api', 1, { run: 8, state: 'working' }), part('page', 1, { run: 9, state: 'working' })];
        const steps: Step[] = [{ does: 'reads', what: 'page/index.tsx' }];
        const given = { run: { team: true }, steps: stepsTo('agent', 'current', TEAM_STEPS) };
        const record = atWork([working(8, {}), working(9, { steps })], { team: team(parts) }, given);
        expect(row(castOf(record), 'part:0', 'Now', record)).toBe('Starting');
        expect(row(castOf(record), 'part:1', 'Now', record)).toBe('Reads index.tsx');
        expect(row(castOf(record), 'lead', 'Now', record)).toBeUndefined();
    });

    it('is on the lead’s card while it plans', () => {
        const given = { run: { team: true }, steps: stepsTo('plan', 'current', TEAM_STEPS) };
        const record = atWork([working(7, { plans: true })], { team: team(null) }, given);
        expect(row(castOf(record), 'lead', 'Now', record)).toBe('Planning');
    });
});

describe('where a card leads', () => {
    const leads = (key: string, run: Partial<AgentRun>, more = {}) => {
        const record = told({ run, steps: stepsTo('merged', 'done'), rules: { readers }, more });
        return card(castOf(record), key, record).link?.href ?? null;
    };
    const changes = [{ path: 'a', kind: 'modified' }] as never;
    const read = { events: [event('reviewed', { reviewer: 'style', findings: 1 })] };
    const guided = { guide: { by: 'claude-code', at: null, guide: {}, why_not: null, command: null } };

    it('is a place the page has', () => {
        expect(leads('agent', { changes, patch_hash: 'ab' })).toBe('#changes');
        expect(leads('guide', { patch_hash: 'ab' }, guided)).toBe('#changes');
        expect(leads('reader:style', { review: { risk: {} } as never }, read)).toBe('#risk');
    });

    it('is nowhere when the page has no such place', () => {
        // A change that a rule refused has files, but no patch to read.
        expect(leads('agent', { changes })).toBeNull();
        expect(leads('guide', {}, guided)).toBeNull();
        expect(leads('reader:style', {}, read)).toBeNull();
        expect(leads('reader:style', { review: { risk: null } as never }, read)).toBeNull();
    });
});
