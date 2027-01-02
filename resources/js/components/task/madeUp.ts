/* Made-up runs, for this folder's tests and for the task on the website. */

import type {
    AgentRun,
    LoopRules,
    PartOf,
    PlannedPart,
    RunEvent,
    RunStep,
    StepState,
    Team,
    TeamPart,
} from '../../types';
import type { Told } from '../map/story';

const BUILD = ['sealed', 'agent', 'scope', 'verified', 'approved', 'delivered', 'merged'];

/** A run's steps in the order of `keys`, done up to `here`, which is `state`. */
export const stepsTo = (here: string, state: StepState, keys = BUILD): RunStep[] =>
    keys.map((key, index) => ({
        key,
        label: key,
        state: index < keys.indexOf(here) ? 'done' : key === here ? state : 'waiting',
        at: null,
    }));

export const event = (kind: string, payload: object = {}): RunEvent => ({
    id: 1,
    seq: 1,
    kind,
    payload: JSON.stringify(payload),
    hash: '',
    created_at: '2026-12-27T10:00:00Z',
});

export const rules: LoopRules = {
    protected: ['.github/**', '.git/**', '.tollgate/**'],
    writable: [],
    max_changed_files: null,
    checks: ['tests'],
    reviewers: [],
    readers: [],
    requester_may_approve: true,
    attempts: 3,
    retries_checks: false,
    team_size: 4,
    test_writer: true,
};

interface Given {
    run?: Partial<AgentRun>;
    steps?: RunStep[];
    rules?: Partial<LoopRules>;
    more?: Partial<Told>;
}

/** What a run's page knows, for a run of one agent that is at work unless `given` says otherwise. */
export function told({ run = {}, steps = stepsTo('agent', 'current'), rules: ruled = {}, more = {} }: Given = {}) {
    return {
        run: {
            id: 7,
            mode: 'build',
            status: 'running',
            agent: 'claude-code',
            attempt: 1,
            ticket: 'Fix the month report',
            notes: null,
            failed_checks: null,
            changes: null,
            patch_hash: null,
            improvement: null,
            violations: null,
            report: null,
            review: null,
            failure: null,
            team: false,
            team_run_id: null,
            carries_on: false,
            shortens: null,
            tests_first: false,
            delivery: null,
            outcome: null,
            route: null,
            ...run,
        },
        project: { id: 1, name: 'app', code_host: 'github' },
        steps,
        events: [],
        gateway: [],
        loopRules: { ...rules, ...ruled },
        week: null,
        ownComputer: null,
        requester: { name: 'Sam', you: true },
        approvers: [],
        mayDecide: true,
        canApprove: false,
        approvedByYou: false,
        approvals: null,
        declinedFor: null,
        team: null,
        part: null,
        next: null,
        mostCalls: 200,
        security: null,
        guide: null,
        proof: null,
        lessons: null,
        usedBy: [],
        home: undefined,
        checking: null,
        ...more,
    } as unknown as Told;
}

export const part = (title: string, step: number, more: Partial<TeamPart> = {}): TeamPart => ({
    title,
    task: `Do ${title}`,
    paths: [`${title}/**`],
    step,
    state: 'later',
    run: null,
    since: null,
    until: null,
    files: null,
    said: null,
    failure: null,
    spent_cents: null,
    ...more,
});

export const team = (parts: (TeamPart | PlannedPart)[] | null, more: Partial<Team> = {}): Team => ({
    led: true,
    tests: null,
    see_first: true,
    plan: parts && { summary: '', parts: parts as TeamPart[] },
    failure: null,
    changed: false,
    started_at: null,
    started_by: null,
    joined_steps: 0,
    most: 4,
    can_start: true,
    spent_cents: 0,
    plan_tokens: 0,
    ...more,
});

export const TEAM_STEPS = ['sealed', 'plan', 'tests', 'agent', 'scope', 'verified', 'approved', 'delivered', 'merged'];
/** For one agent's part of a team's task, and for a run that only reads. */
export const PART_STEPS = ['sealed', 'agent', 'scope', 'finished'];

/** What the page of one agent of a team is told of its part. */
export const partOf = (more: Partial<PartOf> = {}): PartOf => ({
    run: 3,
    task: 'Fix the month report',
    title: 'api',
    paths: ['api/**'],
    tests: false,
    tested: false,
    number: 1,
    of: 2,
    ...more,
});

/** A lead, a test writer, two agents at the same time and one after them. */
export const fiveParts = (states: TeamPart['state'][] = []) =>
    [
        part('The tests', 1, { tests: true, paths: ['tests/**'] }),
        part('api', 2),
        part('screens', 2),
        part('docs', 3),
    ].map((one, index) => ({ ...one, state: states[index] ?? one.state }));
