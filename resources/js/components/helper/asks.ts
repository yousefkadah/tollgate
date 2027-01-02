import type { AgentRun, RunStatus } from '../../types';
import type { RunProof } from '../proof/words';

/** Something to ask on a page, in words a person would use. */
export interface Ask {
    says: string;
    /** What to type after `/tollgate`, where the words alone don't say which run or rules are meant. */
    typed?: string;
    /** Whether the answer is in what Tollgate did, not in how it is set up. Only their own Claude Code reads that. */
    reads?: true;
}

const after: Record<RunStatus, (run: number) => Ask[]> = {
    queued: () => [{ says: 'What happens to a run before I see it?' }],
    running: (run) => [
        { says: 'What is it doing now?', typed: `What is run ${run} doing now?`, reads: true },
        { says: 'What happens after this?', typed: `What happens to run ${run} when its agent is done?`, reads: true },
    ],
    awaiting_plan: (run) => [
        { says: 'Explain this plan', typed: `Explain the team’s plan in run ${run}`, reads: true },
        {
            says: 'Is this a good split?',
            typed: `Is the plan in run ${run} a good way to split the task?`,
            reads: true,
        },
        { says: 'When is one agent better than a team?' },
    ],
    awaiting_approval: (run) => [
        { says: 'Explain this change', typed: `Explain the change in run ${run}`, reads: true },
        {
            says: 'What should I check before I approve?',
            typed: `What should I check in run ${run} before I approve?`,
            reads: true,
        },
        { says: 'Write what to send back', typed: `Write what to send run ${run} back with`, reads: true },
    ],
    approved: (run) => [{ says: 'What was approved?', typed: `What did run ${run} change?`, reads: true }],
    delivered: (run) => [
        { says: 'What was delivered?', typed: `What did run ${run} deliver?`, reads: true },
        { says: 'What is left for me?', typed: `What is left for me to do after approving run ${run}?`, reads: true },
        { says: 'What should come next?', typed: `What should come after run ${run}? Fill in the task`, reads: true },
    ],
    completed: (run) => [
        { says: 'Sum up what it found', typed: `Sum up what run ${run} found`, reads: true },
        { says: 'Turn it into a task', typed: `Turn what run ${run} found into a task`, reads: true },
    ],
    failed: (run) => stopped(run),
    rejected: (run) => stopped(run),
    blocked: (run) => stopped(run),
    declined: (run) => stopped(run),
    stopped: (run) => stopped(run),
    sent_back: (run) => [
        { says: 'What was it sent back for?', typed: `What was run ${run} sent back for?`, reads: true },
    ],
};

function stopped(run: number): Ask[] {
    return [
        { says: 'Why did it stop?', typed: `Why did run ${run} stop?`, reads: true },
        { says: 'Write a better task', typed: `Write a better task than run ${run} had`, reads: true },
    ];
}

const rules: Ask[] = [
    { says: 'Explain my rules in plain words' },
    { says: 'Which rules am I missing?' },
    { says: 'Protect my most sensitive files' },
];

/** What to ask on each page, most useful first. Three fit on one line. */
const pages: Record<string, (props: Record<string, unknown>) => Ask[]> = {
    Dashboard: () => [
        { says: 'What needs me now?', reads: true },
        { says: 'What happened this week?', reads: true },
        { says: 'What should I do next?' },
    ],
    'Projects/Index': () => [
        { says: 'Which project should agents start with?' },
        { says: 'What does each project still need?' },
    ],
    'Projects/Create': () => [{ says: 'What makes a good check?' }, { says: 'What should no agent touch?' }],
    'Projects/Edit': () => [
        { says: 'What happens to runs when I change this?' },
        {
            says: 'What comes of Sentry here?',
            typed: 'What does Tollgate propose from Sentry, PagerDuty or Datadog, and what does a project need for it?',
        },
    ],
    'People/Index': () => [
        { says: 'Which role should someone get?', typed: 'Which role should I give someone who joins?' },
        { says: 'When does it take two people?', typed: 'What takes a second person’s word here, and why?' },
    ],
    'People/Microsoft': () => [
        { says: 'What do I need at Microsoft?', typed: 'What do I need at Microsoft to let people sign in here?' },
        { says: 'What if someone leaves?', typed: 'What happens here when someone’s Microsoft account is closed?' },
    ],
    'People/GitHub': () => [
        {
            says: 'What will the app see?',
            typed: 'What can the app for signing in with GitHub see of my organization there?',
        },
        {
            says: 'What if someone leaves?',
            typed: 'What happens here when someone is no longer a member of our organization at GitHub?',
        },
    ],
    'You/Index': () => [
        { says: 'What is a second step?', typed: 'What does a second step protect me from?' },
        { says: 'What may an API token do?' },
    ],
    'Activity/Index': () => [
        { says: 'What stands out here?', typed: 'What stands out in the activity of the last days?', reads: true },
        { says: 'Can anyone change this record?' },
    ],
    'RuleSets/Index': () => rules,
    'RuleSets/Show': () => rules,
    'RuleVersions/Create': () => [{ says: 'Which rules am I missing?' }, { says: 'What do most people limit?' }],
    'RuleVersions/Show': ({ version }) => {
        const { id } = version as { id: number };
        return [
            { says: 'What does this version change?', typed: `What does rule version ${id} change?`, reads: true },
            { says: 'Is anything looser now?', typed: `Does rule version ${id} loosen anything?`, reads: true },
        ];
    },
    'RuleVersions/Replay': ({ version }) => {
        const { id } = version as { id: number };
        return [{ says: 'What does this version change?', typed: `What does rule version ${id} change?`, reads: true }];
    },
    'RuleDrafts/Show': () => [{ says: 'Explain my rules in plain words' }],
    'Wishes/Index': () => [
        { says: 'Help me write a wish', typed: 'Ask me what you need to know, and write a wish with me' },
        { says: 'A wish or a run?', typed: 'When do I write a wish, and when do I start a run myself?' },
    ],
    'Wishes/Show': () => [
        { says: 'What happens after my yes?', typed: 'What happens once I say yes to the plan of a wish?' },
        { says: 'What if a task stops?', typed: 'What happens to the other tasks of a wish when one stops?' },
        { says: 'Should I cut it smaller?', typed: 'How do I see that a wish is too big for one plan?' },
    ],
    'Runs/Index': () => [
        { says: 'What needs me now?', reads: true },
        { says: 'Why do my runs stop?', reads: true },
        { says: 'What should an agent do next?', reads: true },
    ],
    'Security/Index': () => [
        { says: 'What should I fix first?', typed: 'Which open security point should I fix first?', reads: true },
        { says: 'What does each list protect me from?' },
    ],
    'Runs/Create': () => [
        { says: 'Write the task with me' },
        {
            says: 'One agent, a team or a test writer?',
            typed: 'Is this a task for one agent or a team, and should another agent write the tests first?',
        },
        { says: 'What should an agent do next?', reads: true },
    ],
    'Runs/Show': ({ run, proof }) => {
        const { id, status, mode, team_run_id, tests_first } = run as AgentRun;
        if (status === 'completed' && team_run_id) {
            return [
                { says: 'What did this agent change?', typed: `Explain what run ${id} changed`, reads: true },
                { says: 'How do the parts fit together?', typed: `Explain what run ${team_run_id} does`, reads: true },
            ];
        }
        if (status === 'completed' && mode === 'analyze') {
            const first = `Which points of the report of run ${id} should I fix first, and which fit in one run?`;
            return [
                { says: 'What should I fix first?', typed: first, reads: true },
                { says: 'Explain this report', typed: `Explain the report of run ${id} in plain words`, reads: true },
            ];
        }
        if (status === 'awaiting_approval' && tests_first) {
            const prove = `What do the new tests in run ${id} prove, and what do they miss?`;
            return [...after[status](id).slice(0, 2), { says: 'What do the tests prove?', typed: prove, reads: true }];
        }
        if (status === 'awaiting_approval' && (proof as RunProof | null)?.stands?.verdict) {
            const gone = `Is the bug of run ${id} gone, and what do the steps that show it leave out?`;
            return [...after[status](id).slice(0, 2), { says: 'Is the bug really gone?', typed: gone, reads: true }];
        }
        return after[status](id);
    },
    'Improvements/Index': () => [
        { says: 'Which proposal first?', reads: true },
        { says: 'Where do proposals come from?' },
    ],
    'Improvements/Show': ({ improvement }) => {
        const { id } = improvement as { id: number };
        return [
            { says: 'Explain this proposal', typed: `Explain proposal ${id}`, reads: true },
            { says: 'Is it worth doing now?', typed: `Is proposal ${id} worth doing now?`, reads: true },
        ];
    },
    'Lessons/Index': () => [
        { says: 'Which lessons should I keep?', reads: true },
        { says: 'Is any lesson out of date?', reads: true },
        { says: 'What makes a good lesson?' },
    ],
    'Harness/Index': () => [
        { says: 'Which of these files reach my agent?' },
        { says: 'How long should CLAUDE.md be?' },
        { says: 'What should go into the rules instead?' },
    ],
    'Structure/Index': () => [
        { says: 'Which suggestion first?', typed: 'Which structure suggestion should I start first?', reads: true },
        { says: 'What does a study read?' },
    ],
    'Autopilot/Index': () => [
        { says: 'What would start by itself today?' },
        { says: 'How do I turn it on safely?', typed: 'How do I turn on autopilot safely?' },
    ],
    'Metrics/Index': () => [
        { says: 'What do the numbers say?', reads: true },
        { says: 'What should I change?', typed: 'What should I change, going by the numbers?', reads: true },
    ],
    'Integrations/Index': () => [
        { says: 'What should I connect next?' },
        { says: 'What can Tollgate do there?', typed: 'What does Tollgate do in the services I connect?' },
    ],
    'Routes/Index': () => [{ says: 'Which AI do I need?' }, { says: 'How do I keep the cost down?' }],
    'Accounts/Index': () => [{ says: 'What can my plan do here?' }, { says: 'Which AI do I need?' }],
    'Notifications/Index': () => [
        { says: 'What should I be told about?' },
        { says: 'Tell my team when a change waits' },
    ],
    'Exports/Index': () => [{ says: 'What is in an export, and who needs one?' }],
};

/** What to ask on the page `component`. `claude` is whether their own Claude Code can be asked. */
export function asksOn(component: string, props: Record<string, unknown>, claude: boolean): Ask[] {
    return (pages[component]?.(props) ?? []).filter((ask) => claude || !ask.reads);
}

/** What to ask about one run, wherever it is named. */
export const asksAbout = (run: Pick<AgentRun, 'id' | 'status'>, claude: boolean): Ask[] =>
    after[run.status](run.id).filter((ask) => claude || !ask.reads);

/** What a person types in Claude Code to ask `question`, on one line. */
export const command = (question: string) => `/tollgate ${question.replace(/\s+/g, ' ').trim()}`.trimEnd();
