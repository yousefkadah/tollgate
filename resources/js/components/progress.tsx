import type { AgentRun, RunStatus, RunStep, StepState } from '../types';
import { Icon, type IconName } from './icons';
import { OWN_COMPUTER } from './rules/summary';

/** One step of a stepper: what it is, a line under it, and how far it got. */
export interface StepperItem {
    label: string;
    detail: string;
    state: StepState;
    /** Shown in a done step's circle instead of a check. */
    icon?: IconName;
    /** A done step that needs attention, such as a signal that came back. */
    warn?: boolean;
}

const circle: Record<StepState, string> = {
    done: 'bg-sign text-white',
    current: 'border-2 border-live bg-white text-live-deep',
    failed: 'bg-stop text-white',
    waiting: 'border-2 border-rule bg-white text-muted',
};

const line = (state: StepState) => (state === 'waiting' ? 'bg-rule' : state === 'failed' ? 'bg-stop/60' : 'bg-sign');

/**
 * Steps joined by a line, coloured as far as the work has got: a row, or a column on a narrow screen.
 * With `onPick` each step is a button, and the one `picked` is marked.
 */
export function Stepper({
    items,
    picked,
    onPick,
}: {
    items: StepperItem[];
    picked?: number;
    onPick?: (index: number) => void;
}) {
    return (
        <ol className="flex flex-col gap-3 sm:flex-row sm:items-start sm:gap-0">
            {items.map((step, index) => {
                const next = items[index + 1];
                const Step = onPick ? 'button' : 'div';
                return (
                    <li key={step.label} className="relative min-w-0 sm:flex-1">
                        {index > 0 && (
                            <span
                                className={`absolute top-3.5 right-1/2 hidden h-0.5 w-full -translate-y-1/2 sm:block ${line(step.state)}`}
                                aria-hidden="true"
                            />
                        )}
                        {next && (
                            <span
                                className={`absolute top-7 -bottom-3 left-3.5 w-0.5 -translate-x-1/2 sm:hidden ${line(next.state)}`}
                                aria-hidden="true"
                            />
                        )}
                        <Step
                            {...(onPick && {
                                type: 'button' as const,
                                onClick: () => onPick(index),
                                'aria-pressed': picked === index,
                            })}
                            className="group flex w-full items-start gap-3 text-left sm:flex-col sm:items-center sm:gap-0 sm:text-center"
                        >
                            <span
                                className={`relative z-10 flex size-7 shrink-0 items-center justify-center rounded-full text-sm font-semibold ${
                                    step.warn && step.state === 'done' ? 'bg-amber text-ink' : circle[step.state]
                                } ${picked === index ? 'ring-4 ring-live/30' : ''}`}
                                aria-hidden="true"
                            >
                                {step.state === 'done' ? (
                                    step.icon ? (
                                        <Icon name={step.icon} className="size-4" />
                                    ) : (
                                        <Icon name="check" className="size-4" />
                                    )
                                ) : step.state === 'failed' ? (
                                    <Icon name="stop" className="size-4" />
                                ) : (
                                    index + 1
                                )}
                                {step.state === 'current' && (
                                    <span className="absolute inset-0 animate-ping rounded-full border-2 border-live opacity-40" />
                                )}
                            </span>
                            <span className="flex min-w-0 flex-col pt-0.5 sm:items-center sm:pt-0">
                                <span
                                    className={`text-sm font-medium sm:mt-2 sm:px-1 ${onPick ? 'group-hover:text-sign' : ''} ${
                                        picked === index ? 'text-sign' : ''
                                    }`}
                                >
                                    {step.label}
                                    <span className="sr-only">: {stateNames[step.state]}</span>
                                </span>
                                <span className="text-xs text-muted sm:px-1">{step.detail}</span>
                            </span>
                        </Step>
                    </li>
                );
            })}
        </ol>
    );
}

const stateNames: Record<StepState, string> = {
    done: 'done',
    current: 'in progress',
    failed: 'stopped here',
    waiting: 'not reached',
};

const bar: Record<StepState, string> = {
    done: 'bg-sign',
    current: 'bg-live animate-pulse',
    failed: 'bg-stop',
    waiting: 'bg-rule/70',
};

/** A run's steps as a strip of short bars, for a row in a list. A done step with `warn` shows amber. */
export function StepStrip({ steps }: { steps: (RunStep & { warn?: boolean })[] }) {
    return (
        <div
            className="flex gap-0.5"
            role="img"
            aria-label={steps.map((step) => `${step.label}: ${stateNames[step.state]}`).join(', ')}
        >
            {steps.map((step) => (
                <span
                    key={step.key}
                    title={`${step.label}: ${stateNames[step.state]}`}
                    className={`h-1.5 w-5 first:rounded-l-full last:rounded-r-full ${
                        step.warn && step.state === 'done' ? 'bg-amber' : bar[step.state]
                    }`}
                />
            ))}
        </div>
    );
}

/** Whether several agents share the run's task: a team plans before they start. */
const isTeam = (steps: RunStep[]) => steps.some((step) => step.key === 'plan');

/** Whether another agent writes the tests before the code. */
const isTested = (steps: RunStep[]) => steps.some((step) => step.key === 'tests');

const doing: Record<string, string> = {
    sealed: 'Sealing a copy',
    scope: 'Checking the scope',
    verified: 'Running the checks',
    delivered: 'Delivering',
    finished: 'Finishing',
};

/**
 * Where a run is now, in a few words: the step it is on or stopped at, or that it ended. `leftAlone`
 * says whether its agent is on a person's own computer and they haven't got it at work.
 */
export function whereItIs(run: Pick<AgentRun, 'status'>, steps: RunStep[], leftAlone = false): string {
    const current = steps.find((step) => step.state === 'current');
    const failed = steps.find((step) => step.state === 'failed');
    if (failed) {
        if (run.status === 'declined') return 'Declined';
        if (run.status === 'stopped') return 'Stopped by a person';
        if (run.status === 'sent_back') return 'Sent back for another attempt';
        if (failed.key === 'merged') return 'Closed without merging';
        if (failed.key === 'plan') return 'Stopped before a plan started';
        if (failed.key === 'tests') return 'The test writer stopped';
        if (failed.key === 'agent' && isTeam(steps)) return 'An agent’s part failed';
        if (failed.key === 'agent' && isTested(steps)) return 'Whoever wrote the code stopped';
        if (failed.key === 'delivered') return 'Delivery refused';
        if (failed.key === 'scope') return 'Stopped by the scope rules';
        if (failed.key === 'verified') return 'Checks failed';
        return `${failed.label} failed`;
    }
    if (current) {
        if (run.status === 'queued') return 'Queued';
        if (current.key === 'approved') return run.status === 'running' ? 'Reviewers at work' : 'Waiting for approval';
        if (current.key === 'merged') return 'Open for review';
        if (current.key === 'plan' && run.status === 'awaiting_plan') return 'The plan waits for a person';
        if (['plan', 'tests', 'agent'].includes(current.key)) {
            if (leftAlone) return 'Claude Code waits for a person';
            if (current.key === 'plan') return 'The lead plans';
            if (current.key === 'tests') return 'One agent writes the tests';
            if (isTeam(steps)) return 'Agents at work';
            return isTested(steps) ? 'Another agent writes the code' : 'Agent at work';
        }
        return doing[current.key] ?? `${current.label}…`;
    }
    const last = steps[steps.length - 1];
    return last?.key === 'merged' ? 'Merged' : last?.key === 'delivered' ? 'Delivered' : 'Finished';
}

/** A step's line under its name on the run page. */
export function stepDetail(run: Pick<AgentRun, 'status' | 'agent'>, step: RunStep): string {
    if (step.state === 'done' || step.state === 'failed') {
        const at = step.at ? new Date(step.at).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' }) : '';
        if (step.state === 'failed') {
            if (step.key === 'merged') return `Closed ${at}`;
            if (run.status === 'declined') return `Declined ${at}`;
            return run.status === 'sent_back' ? `Sent back ${at}` : `Stopped ${at}`;
        }
        return at;
    }
    if (step.state === 'current') {
        if (run.status === 'queued') return 'Queued';
        if (step.key === 'approved') return run.status === 'running' ? 'Reviewers at work' : 'Waiting for approval';
        if (step.key === 'merged') return 'Open for review';
        if (run.status === 'awaiting_plan') return 'Waits for a person';
        if (['plan', 'tests', 'agent'].includes(step.key) && run.agent === OWN_COMPUTER) return 'On their computer';
        return 'In progress';
    }
    return '';
}

/** Runs grouped by what a person needs to know about them. */
export type RunGroup = 'in_progress' | 'awaiting_approval' | 'done' | 'stopped';

export const groupOf: Record<RunStatus, RunGroup> = {
    queued: 'in_progress',
    running: 'in_progress',
    approved: 'in_progress',
    awaiting_plan: 'awaiting_approval',
    awaiting_approval: 'awaiting_approval',
    delivered: 'done',
    completed: 'done',
    rejected: 'stopped',
    failed: 'stopped',
    blocked: 'stopped',
    declined: 'stopped',
    sent_back: 'stopped',
    stopped: 'stopped',
};

/** Its group. One of `leftAlone` waits until a person starts their own Claude Code. */
export const groupFor = ({ id, status }: Pick<AgentRun, 'id' | 'status'>, leftAlone: number[]): RunGroup =>
    leftAlone.includes(id) ? 'awaiting_approval' : groupOf[status];

export const groups: { key: RunGroup; label: string; icon: IconName; dot: string }[] = [
    { key: 'in_progress', label: 'In progress', icon: 'progress', dot: 'bg-live' },
    { key: 'awaiting_approval', label: 'Waiting for a person', icon: 'waiting', dot: 'bg-amber' },
    { key: 'done', label: 'Done', icon: 'check', dot: 'bg-sign' },
    { key: 'stopped', label: 'Stopped', icon: 'stop', dot: 'bg-stop' },
];

/** How long ago `at` was, such as `5 min ago`. */
export function ago(at: string): string {
    const seconds = Math.max(0, (Date.now() - new Date(at).getTime()) / 1000);
    if (seconds < 60) return 'just now';
    if (seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
    if (seconds < 86400) return `${Math.floor(seconds / 3600)} h ago`;
    if (seconds < 7 * 86400) return `${Math.floor(seconds / 86400)} d ago`;
    return new Date(at).toLocaleDateString();
}
