import { describe, expect, it } from 'vite-plus/test';

import type { Claude, Stopped } from '../ownComputer/words';
import { TEAM_STEPS, fiveParts, stepsTo, team, told } from '../task/madeUp';
import { type Told, tell } from './story';

const atWork = (mode: 'analyze' | 'build', route: 'anthropic' | null = null) => {
    const steps = stepsTo('agent', 'current');
    return tell(
        steps.find(({ key }) => key === 'agent')!,
        told({ run: { mode, route }, steps }),
        null,
    ).text;
};

describe('what an agent at work is said to do', () => {
    it('edits its copy, or only reads it', () => {
        expect(atWork('build')).toBe('It edits the copy inside its sandbox.');
        expect(atWork('analyze')).toBe('It only reads the copy inside its sandbox.');
        for (const mode of ['build', 'analyze'] as const) {
            expect(atWork(mode, 'anthropic')).toContain('inside its sandbox, and reaches its model only through');
        }
    });
});

describe('a run that only reports', () => {
    const ends = (mode: 'analyze' | 'assist', findings: string | null) => {
        const steps = stepsTo('completed', 'done', ['sealed', 'agent', 'scope', 'completed']);
        return tell(
            steps.find(({ key }) => key === 'completed')!,
            told({ run: { mode, findings }, steps }),
            null,
        );
    };

    it('leads to its report', () => {
        const { title, action } = ends('analyze', 'The link to the shop leads nowhere.');
        expect(title).toBe('The report is ready');
        expect((action as { props: { href: string } }).props.href).toBe('#report');
        expect(ends('analyze', null).action).toBeUndefined();
        expect(ends('assist', null).action).toBeUndefined();
    });
});

describe('what a run on someone’s own computer says it needs', () => {
    const says = (ownComputer: Told['ownComputer'], more: Partial<Told> = {}) => {
        const steps = stepsTo('agent', 'current');
        const record = told({ run: { agent: 'claude-code-local' }, steps, more: { ownComputer, ...more } });
        return tell(
            steps.find(({ key }) => key === 'agent')!,
            record,
            null,
        );
    };
    const claude = (more: Partial<Claude> = {}): Claude => ({
        may_start: true,
        why_not: null,
        in_terminal: false,
        at_work: null,
        stopped: null,
        notes: [],
        instructions: null,
        ...more,
    });
    const stopped: Stopped = { why: 'nothing', title: null, detail: null, said: 'Which page?', changed: [], at: '' };
    const working = { by: 'page', since: null, stopping: false, agents: [] } as NonNullable<Claude['at_work']>;

    it('is their press, or their terminal where the page can’t start it', () => {
        const waits = { yours: true, opened: false };
        expect(says({ ...waits, claude: claude() })).toMatchObject({ title: 'Start Claude Code', tag: 'Your turn' });
        for (const terminal of [{ may_start: false }, { in_terminal: true }]) {
            expect(says({ ...waits, claude: claude(terminal) }).title).toBe('Open Claude Code to start');
        }
        expect(says({ ...waits, begun: true, claude: claude() }).title).toBe('Claude Code isn’t open any more');
        expect(says({ yours: false, opened: false }).title).toBe('Waiting for Sam');
    });

    it('is to read the ticket that nobody read yet, before Claude Code does', () => {
        const steps = stepsTo('agent', 'current');
        const at = (begun: boolean) =>
            tell(
                steps.find(({ key }) => key === 'agent')!,
                told({
                    run: { agent: 'claude-code-local', by_itself: 'marked_ticket' },
                    steps,
                    more: { ownComputer: { yours: true, opened: false, begun, claude: claude() } },
                }),
                null,
            );
        expect(at(false).title).toBe('Read the ticket first');
        expect(at(false).action).toMatchObject({ props: { href: '#own-computer' } });
        expect(at(true).title).toBe('Claude Code isn’t open any more');
    });

    it('is nothing while Claude Code is at work', () => {
        const at = says({ yours: true, opened: true, begun: true, claude: claude({ at_work: working }) });
        expect(at.tone).toBe('now');
        expect(at.text).toContain('close this page');
        const terminal = claude({ at_work: { ...working, by: 'terminal' } });
        expect(says({ yours: true, opened: true, begun: true, claude: terminal }).tone).toBe('you');
    });

    it('is their answer once it stopped', () => {
        const at = says({ yours: true, opened: false, begun: true, claude: claude({ stopped }) });
        expect(at).toMatchObject({ tag: 'Your turn', tone: 'you' });
        expect(at.title).toContain('has a question');
    });

    it('is the same for the agents of a team, together', () => {
        const parts = fiveParts(['done', 'working', 'working']);
        const steps = stepsTo('agent', 'current', TEAM_STEPS);
        const step = steps.find(({ key }) => key === 'agent')!;
        const at = (own: Told['ownComputer']) =>
            tell(
                step,
                told({
                    run: { agent: 'claude-code-local', team: true },
                    steps,
                    more: { team: team(parts), ownComputer: own },
                }),
                null,
            );
        expect(at({ yours: true, opened: false, claude: claude() }).title).toBe('Start your team');
        expect(at({ yours: true, opened: true, claude: claude({ at_work: working }) }).title).toBe(
            '4 agents share the task',
        );
    });
});
