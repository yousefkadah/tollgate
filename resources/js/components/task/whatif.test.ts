import { describe, expect, it } from 'vite-plus/test';

import { castOf, everyone } from './cast';
import { PART_STEPS, TEAM_STEPS, fiveParts, part, stepsTo, team, told } from './madeUp';
import { spotOf } from './track';
import { type WhatIf, goesWell, trackIn, whatIfs } from './whatif';

type Given = Parameters<typeof told>[0];

const all = (given: Given = {}): WhatIf[] => {
    const record = told(given);
    return whatIfs(record, castOf(record));
};
const keys = (given: Given = {}) => all(given).map((one) => one.key);
const story = (key: string, given: Given = {}) => all(given).find((one) => one.key === key)!;
const ends = ({ moments }: WhatIf) =>
    moments
        .at(-1)!
        .frames.at(-1)!
        .map((load) => load.at);
const says = ({ moments }: WhatIf) => moments.map(({ words }) => `${words!.title} ${words!.text}`).join(' ');

const withTeam: Given = {
    run: { team: true, tests_first: true },
    steps: stepsTo('agent', 'current', TEAM_STEPS),
    more: { team: team(fiveParts(), { joined_steps: 1 }) },
};

describe('what could happen to a task', () => {
    it('is only what its own rules answer', () => {
        expect(keys()).toEqual(['protected', 'wrong', 'back', 'late', 'team']);
        expect(keys({ rules: { checks: [] } })).not.toContain('wrong');
        expect(keys(withTeam)).toEqual(['test', 'beside', 'wrong', 'back', 'late']);
        expect(keys({ run: { mode: 'analyze' } })).toEqual(['protected']);
        expect(keys({ run: { mode: 'assist' } })).toEqual(['protected', 'wrong']);
        expect(keys({ run: { team_run_id: 3 } })).toEqual(['beside']);
        expect(all({ more: { loopRules: null } })).toEqual([]);
    });

    it('is never what did happen', () => {
        const failed = (step: string, status: 'failed' | 'rejected' | 'sent_back' | 'blocked') =>
            keys({ run: { status }, steps: stepsTo(step, 'failed') });
        expect(failed('scope', 'rejected')).toEqual(['wrong', 'back', 'late', 'team']);
        expect(failed('verified', 'failed')).toEqual(['protected', 'back', 'late', 'team']);
        expect(failed('approved', 'sent_back')).toEqual(['protected', 'wrong', 'late', 'team']);
        expect(failed('delivered', 'blocked')).toEqual(['protected', 'wrong', 'back', 'team']);
        expect(keys({ ...withTeam, steps: stepsTo('scope', 'failed', TEAM_STEPS) })).toEqual(['wrong', 'back', 'late']);
    });

    it('stops a protected file at the rules, and names what protects it', () => {
        const one = story('protected');
        expect(ends(one)).toEqual(['back']);
        expect(says(one)).toContain('.github/**');
        expect(says(story('protected', { rules: { protected: ['.git/**', '.tollgate/**'] } }))).toContain('.git/**');
        expect(says(story('protected', { run: { mode: 'analyze' } }))).toMatch(/changes nothing|only read/);
    });

    it('stops the whole team when one agent leaves its part', () => {
        const one = story('beside', withTeam);
        expect(says(one)).toContain('screens');
        expect(one.moments.at(-1)!.states!['part:1']).toBe('failed');
        expect(one.moments.at(-1)!.states!['part:2']).toBe('stopped');
        expect(ends(one)).toContain('back');
    });

    it('tries failed checks again only where the rules do, and attempts are left', () => {
        const again = { rules: { retries_checks: true, attempts: 3 } };
        expect(ends(story('wrong', again))).toEqual(['back', 'yard:agent']);
        expect(says(story('wrong', again))).toContain('Attempt 2 of 3');
        expect(ends(story('wrong'))).toEqual(['back']);
        expect(ends(story('wrong', { ...again, run: { attempt: 3 } }))).toEqual(['back']);
        // The tests stay as they are, so only the code is worked on again.
        const tested = { ...withTeam, rules: { retries_checks: true } };
        expect(ends(story('wrong', tested))).toEqual(['back', 'yard:part:1']);
    });

    it('lets a change come back to its person, unless no attempt is left', () => {
        const one = story('back');
        expect(one.moments.map((moment) => moment.frames.at(-1)![0].at)).toContain('yard:agent');
        expect(ends(one)).toEqual(['gate']);
        const first = story('back', withTeam).moments.find((moment) => moment.key === 'notes')!;
        expect(first.frames.at(-1)![0].at).toBe('yard:part:0');
        expect(keys({ run: { attempt: 3 } })).not.toContain('back');
    });

    it('never lets out what changed after the approval', () => {
        const one = story('late');
        const everywhere = one.moments.flatMap(({ frames }) => frames.flat().map((load) => load.at));
        expect(ends(one)).toEqual(['back']);
        expect(everywhere).not.toContain('host');
        expect(everywhere).not.toContain('bridge');
    });

    it('shows one agent’s task as a team’s', () => {
        const one = story('team');
        const roles = everyone(one.cast).map((member) => member.role);
        expect(roles.slice(0, 4)).toEqual(['lead', 'tests', 'coder', 'coder']);
        expect(ends(one)).toEqual(['gate']);
        expect(
            keys({ run: { tests_first: true }, more: { team: team([part('t', 1), part('c', 2)], { led: false }) } }),
        ).not.toContain('team');
    });

    it('has words for every moment, and a road on which all of it can stand', () => {
        const steps = stepsTo('agent', 'current', PART_STEPS);
        const kinds: Given[] = [{}, withTeam, { run: { mode: 'analyze' }, steps }, { run: { team_run_id: 3 }, steps }];
        for (const given of kinds) {
            const record = told(given);
            const on = goesWell(record, castOf(record));
            expect(on).not.toBeNull();
            for (const one of [...whatIfs(record, castOf(record)), on!]) {
                const track = trackIn(record, one);
                for (const { key, words, frames } of one.moments) {
                    expect(words, `${one.key} ${key}`).toBeTruthy();
                    for (const load of frames.flat()) expect(spotOf(track, load.at).x).not.toBeNaN();
                }
            }
        }
    });
});

describe('how a task will go', () => {
    const well = (given: Given = {}) => {
        const record = told(given);
        return goesWell(record, castOf(record));
    };
    const way = (given: Given = {}) => well(given)?.moments.map((moment) => moment.key) ?? null;
    const planned: Given = {
        run: { team: true, tests_first: true, status: 'awaiting_plan' },
        steps: stepsTo('plan', 'current', TEAM_STEPS),
        more: { team: team(fiveParts()) },
    };

    it('is all of a plan that waits for its start, up to the gate', () => {
        const one = well(planned)!;
        expect(one.start).toEqual([{ id: 0, at: 'plan', carries: 'The plan' }]);
        expect(way(planned)).toEqual([
            'crew:0',
            'lock',
            'crew:1',
            'join:1',
            'crew:2',
            'join:2',
            'scope',
            'verified',
            'gate',
        ]);
        expect(ends(one)).toEqual(['gate']);
        const at = (key: string) => one.moments.find((moment) => moment.key === key)!.states!;
        expect(at('crew:0')).toMatchObject({ lead: 'done', 'part:0': 'working', 'part:1': 'ahead' });
        expect(at('crew:1')).toMatchObject({ 'part:0': 'done', 'part:1': 'working', 'part:2': 'working' });
        expect(at('gate')).toMatchObject({ 'part:0': 'done', 'part:3': 'done' });
    });

    it('is what is left of a task that is on its way', () => {
        expect(way(withTeam)).toEqual(['join:1', 'crew:2', 'join:2', 'scope', 'verified', 'gate']);
        expect(way()).toEqual(['scope', 'verified', 'gate']);
        expect(way({ run: { team_run_id: 3 }, steps: stepsTo('agent', 'current', PART_STEPS) })).toEqual([
            'scope',
            'finished',
        ]);
    });

    it('begins with the agent where nobody has opened it yet', () => {
        const waits: Given = { more: { ownComputer: { yours: true, opened: false } } };
        expect(way(waits)).toEqual(['crew:0', 'scope', 'verified', 'gate']);
        expect(well(waits)!.start[0].at).toBe('garage');
        expect(
            well(waits)!
                .moments[0].frames.flat()
                .some((load) => load.tone),
        ).toBe(false);
    });

    it('isn’t told of a task that is at the gate, or that ended', () => {
        expect(way({ run: { status: 'awaiting_approval' }, steps: stepsTo('approved', 'current') })).toBeNull();
        expect(way({ run: { status: 'failed' }, steps: stepsTo('verified', 'failed') })).toBeNull();
        expect(way({ run: { status: 'delivered' }, steps: stepsTo('merged', 'current') })).toBeNull();
    });

    it('waits for a plan before it says who works', () => {
        expect(way({ ...planned, run: { team: true }, more: { team: team(null) } })).toBeNull();
    });

    it('says so when nothing tests the change', () => {
        expect(says(well({ rules: { checks: [] } })!)).toContain('no check');
        expect(says(well()!)).not.toContain('no check');
    });
});
