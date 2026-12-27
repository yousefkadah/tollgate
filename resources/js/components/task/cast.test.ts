import { describe, expect, it } from 'vite-plus/test';

import type { RunProof } from '../proof/words';
import type { RunSecurity } from '../security/types';
import { type Cast, cardOf, castOf, everyone } from './cast';
import { TEAM_STEPS, event, fiveParts, part, stepsTo, team, told } from './madeUp';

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

/** What a card says under `label`. */
const row = (cast: Cast, key: string, label: string, record = told()) => {
    const member = everyone(cast).find((one) => one.key === key)!;
    return cardOf(member, record, cast)
        .rows.find((one) => one.label === label)
        ?.items.join(' ');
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
        expect(says('part:1', 'May change')).toBe('api/**');
        expect(says('part:0', 'May change')).toBe('tests/**');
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
        expect(says('part:1', 'Got')).toMatch(/tests, locked/);
        expect(says('part:1', 'Got')).not.toMatch(/agents before/);
        expect(says('part:3', 'Got')).toMatch(/agents before/);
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
        expect(row(castOf(silent), 'reader:style', 'Handed over', silent)).toMatch(/it timed out/);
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
});
