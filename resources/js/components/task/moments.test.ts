import { describe, expect, it } from 'vite-plus/test';

import { Fleet, wayBetween } from '../road/traffic';
import { type Cast, castOf } from './cast';
import { type Moment, type Tale, played, statesAt, taleOf, trackFor } from './moments';
import { TEAM_STEPS, event, fiveParts, stepsTo, team, told } from './madeUp';
import { type Track, spotOf } from './track';

type Given = Parameters<typeof told>[0];

const tale = (given: Given = {}): { tale: Tale; cast: Cast; track: Track } => {
    const record = told(given);
    const cast = castOf(record);
    return { tale: taleOf(record, cast), cast, track: trackFor(record, cast) };
};
const keys = (moments: Moment[]) => moments.map((moment) => moment.key);
const here = (given: Given) => {
    const { moments, here: at } = tale(given).tale;
    return moments[at].key;
};
/** Where the trucks end up in a run's story as it stands. */
const ends = (given: Given) => {
    const { moments, here: at } = tale(given).tale;
    return moments[at].frames.at(-1)!.map((load) => load.at);
};
const readers = [{ does: 'review' as const, name: 'style', agent: 'codex' }];
const crowd: Given = {
    run: { team: true, tests_first: true },
    steps: stepsTo('merged', 'current', TEAM_STEPS),
    rules: { readers },
    more: { team: team(fiveParts(['done', 'done', 'done', 'done']), { joined_steps: 3 }) },
};

describe('a run’s story', () => {
    it('is one agent’s way from the project to the code host', () => {
        expect(keys(tale().tale.moments)).toEqual([
            'sealed',
            'crew:0',
            'scope',
            'verified',
            'gate',
            'delivered',
            'merged',
        ]);
    });

    it('has everyone who takes part in it', () => {
        expect(keys(tale(crowd).tale.moments)).toEqual([
            'sealed',
            'lead',
            'plan',
            'crew:0',
            'lock',
            'crew:1',
            'join:1',
            'crew:2',
            'join:2',
            'scope',
            'verified',
            'read',
            'gate',
            'delivered',
            'merged',
        ]);
    });

    it('ends at a person for what nobody delivers, and at the others for one part', () => {
        const analysis = stepsTo('finished', 'done', ['sealed', 'agent', 'scope', 'finished']);
        expect(ends({ run: { mode: 'analyze', status: 'completed' }, steps: analysis })).toEqual(['gate']);
        expect(ends({ run: { team_run_id: 3, status: 'completed' }, steps: analysis })).toEqual(['whole']);
    });

    it('belongs to the steps the page lists', () => {
        const { moments } = tale(crowd).tale;
        const steps = [...new Set(moments.map((moment) => TEAM_STEPS[moment.step]))];
        expect(steps).toEqual(TEAM_STEPS);
    });
});

describe('what the trucks say they carry', () => {
    it('is the task or a part of it on the way in, and how many files on the way out', () => {
        const parts = fiveParts(['done', 'done', 'done', 'later']).map((one, index) => ({
            ...one,
            files: [1, 2, 1, null][index],
        }));
        const { moments } = tale({ ...crowd, more: { team: team(parts, { joined_steps: 2 }) } }).tale;
        const says = (key: string, frame: number) =>
            moments.find((moment) => moment.key === key)!.frames[frame].map((load) => load.carries);
        expect(says('crew:1', 0)).toEqual(['api', 'screens']);
        expect(says('join:1', 0)).toEqual(['2 files', '1 file']);
        expect(says('join:1', 1)).toEqual(['The change so far']);
        // Nobody knows yet what the last one makes.
        expect(says('join:2', 0)).toEqual(['docs']);
    });
});

describe('where the story is now', () => {
    it('is where the run is', () => {
        expect(here({ run: { status: 'queued' }, steps: stepsTo('sealed', 'current') })).toBe('sealed');
        expect(here({})).toBe('crew:0');
        expect(here({ steps: stepsTo('verified', 'current') })).toBe('verified');
        const reading = { steps: stepsTo('approved', 'current'), rules: { readers } };
        expect(here(reading)).toBe('read');
        expect(here({ ...reading, run: { status: 'awaiting_approval' } })).toBe('gate');
        expect(here({ steps: stepsTo('merged', 'done') })).toBe('merged');
    });

    it('is with the team’s agents that are at work', () => {
        const at = (joined_steps: number, more = {}) =>
            here({
                run: { team: true, tests_first: true },
                steps: stepsTo(joined_steps === 0 ? 'tests' : 'agent', 'current', TEAM_STEPS),
                more: { team: team(fiveParts(), { joined_steps }) },
                ...more,
            });
        expect(at(0)).toBe('crew:0');
        expect(at(1)).toBe('crew:1');
        expect(at(2)).toBe('crew:2');
        const planning = { steps: stepsTo('plan', 'current', TEAM_STEPS) };
        expect(at(0, { ...planning, more: { team: team(null) } })).toBe('lead');
        expect(at(0, { ...planning, run: { team: true, status: 'awaiting_plan' } })).toBe('plan');
        const waits = { ...planning, more: { team: team(fiveParts()) } };
        expect(at(0, waits)).toBe('plan');
    });

    it('is the lot for what a rule, a check or a person turned back', () => {
        expect(ends({ run: { status: 'rejected' }, steps: stepsTo('scope', 'failed') })).toEqual(['back']);
        expect(ends({ run: { status: 'failed' }, steps: stepsTo('verified', 'failed') })).toEqual(['back']);
        expect(ends({ run: { status: 'declined' }, steps: stepsTo('approved', 'failed') })).toEqual(['back']);
        expect(ends({ run: { status: 'blocked' }, steps: stepsTo('delivered', 'failed') })).toEqual(['back']);
    });

    it('is still the agent’s own place when it didn’t work out', () => {
        expect(ends({ run: { status: 'failed' }, steps: stepsTo('agent', 'failed') })).toEqual(['yard:agent']);
    });

    it('is with whoever goes on when a person sent the change back', () => {
        const back = { status: 'sent_back' as const };
        expect(ends({ run: back, steps: stepsTo('approved', 'failed') })).toEqual(['yard:agent']);
        const withTests = {
            ...crowd,
            run: { ...crowd!.run, ...back },
            steps: stepsTo('approved', 'failed', TEAM_STEPS),
        };
        expect(ends(withTests)).toEqual(['yard:part:0']);
    });
});

describe('a truck that waits for a person', () => {
    const tones = (given: Given) => {
        const { moments, here: at } = tale(given).tale;
        return moments[at].frames.at(-1)!.map((load) => load.tone ?? null);
    };

    it('stands out at the gate and at the plan', () => {
        const approved = stepsTo('approved', 'current');
        expect(tones({ run: { status: 'awaiting_approval' }, steps: approved })).toEqual(['you']);
        expect(tones({ steps: approved, rules: { readers } })).toEqual([null]);
        const plan = { steps: stepsTo('plan', 'current', TEAM_STEPS), more: { team: team(fiveParts()) } };
        expect(tones({ ...plan, run: { team: true, status: 'awaiting_plan' } })).toEqual(['you']);
    });

    it('stands out in the yard of an agent that a person still has to open', () => {
        const at = (opened: boolean) => tones({ more: { ownComputer: { yours: true, opened } } });
        expect(at(false)).toEqual(['you']);
        expect(at(true)).toEqual([null]);
    });

    it('doesn’t stand out where it only came past', () => {
        const { moments } = tale({ run: { status: 'awaiting_approval' }, steps: stepsTo('approved', 'current') }).tale;
        const before = moments.slice(0, -3).flatMap((moment) => moment.frames.flat());
        expect(before.some((load) => load.tone)).toBe(false);
    });
});

describe('what an agent may touch', () => {
    const says = (given: Given, key: string) =>
        tale(given).tale.moments.find((moment) => moment.key === key)!.words!.text;

    it('says that the tests are locked only when there are any', () => {
        expect(says(crowd, 'crew:1')).toContain('The tests in it are locked, and so is every file outside its part.');
        const plain = { run: { team: true }, steps: crowd!.steps, more: { team: team(fiveParts().slice(1)) } };
        expect(says(plain, 'crew:0')).toContain('Every file outside its part is locked.');
        expect(says(plain, 'crew:0')).not.toContain('tests');
    });
});

describe('how everyone stands while it plays', () => {
    const { tale: whole, cast } = tale(crowd);
    const at = (key: string) => statesAt(cast, whole, keys(whole.moments).indexOf(key));

    it('is at work, done before and not there yet', () => {
        expect(at('crew:1')).toMatchObject({
            lead: 'done',
            'part:0': 'done',
            'part:1': 'working',
            'part:2': 'working',
            'part:3': 'ahead',
            'reader:style': 'ahead',
        });
        expect(at('read')).toMatchObject({ 'part:3': 'done', 'reader:style': 'working' });
    });

    it('is as the run says where it is now', () => {
        const half = tale({
            run: { team: true, tests_first: true },
            steps: stepsTo('agent', 'current', TEAM_STEPS),
            more: { team: team(fiveParts(['kept', 'done', 'working']), { joined_steps: 1 }) },
        });
        expect(statesAt(half.cast, half.tale, half.tale.here)).toMatchObject({
            'part:0': 'kept',
            'part:1': 'done',
            'part:2': 'working',
        });
    });

    it('keeps what became of those who had no answer', () => {
        const silent = tale({
            ...crowd,
            more: { ...crowd!.more, events: [event('reviewed', { reviewer: 'style', no_verdict: 'it timed out' })] },
        });
        const gate = keys(silent.tale.moments).indexOf('gate');
        expect(statesAt(silent.cast, silent.tale, gate)['reader:style']).toBe('nothing');
    });
});

describe('playing it', () => {
    const everything = [
        tale(),
        tale(crowd),
        tale({ steps: stepsTo('scope', 'failed') }),
        tale({ steps: stepsTo('verified', 'failed'), rules: { readers } }),
        tale({ run: { status: 'declined' }, steps: stepsTo('approved', 'failed'), rules: { readers } }),
        tale({
            ...crowd,
            run: { ...crowd!.run, status: 'sent_back' },
            steps: stepsTo('approved', 'failed', TEAM_STEPS),
        }),
    ];

    it('drives every truck the whole way, so none is suddenly somewhere else', () => {
        for (const { tale: one, track } of everything) {
            let before = new Map<number, string>();
            for (const frame of one.moments.slice(0, one.here + 1).flatMap((moment) => moment.frames)) {
                for (const { id, at, from } of frame) {
                    const start = before.get(id) ?? from ?? 'inside';
                    const way = wayBetween(spotOf(track, start as never), spotOf(track, at), []);
                    expect(way, `${start} to ${at}`).not.toBeNull();
                }
                before = new Map(frame.map(({ id, at }) => [id, at]));
            }
        }
    });

    it('comes to rest where it should', () => {
        for (const { tale: one, track } of everything) {
            const fleet = new Fleet();
            for (const frame of one.moments.slice(0, one.here + 1).flatMap((moment) => moment.frames)) {
                const from = new Map(frame.map((load) => [load.id, load.from ?? 'inside']));
                fleet.send(new Map(frame.map(({ id, at }) => [id, spotOf(track, at)])), (id) =>
                    spotOf(track, from.get(id)! as never),
                );
                for (let tick = 0; tick < 4000 && fleet.drive(0.05); tick++);
                for (const { id, at } of frame) {
                    const truck = fleet.trucks.get(id)!;
                    const spot = spotOf(track, at);
                    expect([truck.legs.length, truck.x, truck.z], at).toEqual([0, spot.x, spot.z]);
                }
            }
        }
    });

    it('goes on from what was shown last, and jumps only when somebody picks a moment', () => {
        const { moments } = tale(crowd).tale;
        const on = played(moments, 5, 8, true);
        expect(on.start).toBeNull();
        expect(on.frames).toEqual([6, 7, 8].flatMap((index) => moments[index].frames));
        const back = played(moments, 8, 3, false);
        expect(back.start).toEqual(moments[2].frames.at(-1));
        expect(back.frames).toEqual(moments[3].frames);
        expect(played(moments, null, 4, true)).toEqual({ start: moments[4].frames.at(-1), frames: [] });
        expect(played(moments, 4, 4, true)).toEqual({ start: null, frames: [] });
        // From the start it comes out of the garage again.
        expect(played(moments, 8, 0, false).start!.map((load) => load.at)).toEqual(['inside']);
    });

    it('begins a story of its own where that begins', () => {
        const { moments } = tale().tale;
        const first = [{ id: 0, at: 'garage' as const, carries: 'The change' }];
        expect(played(moments, null, 0, true, first)).toEqual({ start: first, frames: moments[0].frames });
    });
});
