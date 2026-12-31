import { router, usePoll } from '@inertiajs/react';

import type { Project } from '../../types';
import { Said } from '../Said';
import { Icon } from '../icons';
import { Logo } from '../logos';
import { hostNames, lasting } from '../map/LoopScene';
import { AtWork } from '../ownComputer/AtWork';
import type { Working } from '../ownComputer/words';
import { type StepperItem, Stepper } from '../progress';
import { LetClaude } from './LetClaude';
import type { Suggestion } from './Suggested';

/** A project that Claude Code works out the checks of, after a press on the page. */
export interface Preparation {
    id: number;
    name: string;
    folder: string | null;
    code_host: Project['code_host'] | null;
    host_repo: string | null;
    integration_id: number | null;
    /** Which of its answers this is. It has three. */
    attempt: number;
    at_work: boolean;
    since: string;
    stopping: boolean;
    /** The one that has to be done first. */
    waits_for: string | null;
    /** Claude Code, while it reads. */
    agents: Working[];
    /** The step of Tollgate's own try that is under way. */
    doing: Suggestion['doing'];
    /** Whether its checks need an image of their own. */
    builds: boolean;
    suggestion_id: number | null;
    /** Why it ended with nothing to add. */
    problem: string | null;
    said: string | null;
}

const LIVE_MS = 2000;

/** Those at work, live, and those that ended with nothing to add. */
export function Preparing({ organization, preparations }: { organization: number; preparations: Preparation[] }) {
    const atWork = preparations.some((one) => one.at_work);
    const title = atWork ? 'Claude is working this out' : 'Claude didn’t finish this';
    return (
        <section className="mb-8" aria-label={title}>
            {atWork && <Live />}
            <h2 className="mb-4 text-lg font-medium">{title}</h2>
            <ul className="space-y-4">
                {preparations.map((one) => (
                    <Card key={one.id} organization={organization} preparation={one} />
                ))}
            </ul>
        </section>
    );
}

function Live() {
    usePoll(LIVE_MS, { only: ['organizations'] });
    return null;
}

/** How far it has got, from Claude's reading to what is left for the person. */
export function preparationSteps({ at_work: atWork, agents, waits_for: before, doing, builds }: Preparation) {
    const tries = [
        ...(builds ? [{ key: 'image', label: 'Image' }] : []),
        { key: 'checks', label: 'Checks' },
        { key: 'broken_code', label: 'Broken code' },
    ];
    const reads = agents.length > 0 || !doing;
    const now = reads ? -1 : tries.findIndex(({ key }) => key === doing);
    const reading: StepperItem = !atWork
        ? { label: 'Claude reads', detail: 'stopped', state: 'failed' }
        : before
          ? { label: 'Claude reads', detail: 'waits', state: 'waiting' }
          : reads
            ? { label: 'Claude reads', detail: 'now', state: 'current' }
            : { label: 'Claude reads', detail: 'done', state: 'done' };
    return [
        reading,
        ...tries.map(({ label }, index): StepperItem => {
            if (!atWork || index > now) return { label, detail: 'next', state: 'waiting' };
            return index < now ? { label, detail: 'done', state: 'done' } : { label, detail: 'now', state: 'current' };
        }),
        { label: 'You add it', detail: 'after that', state: 'waiting' } satisfies StepperItem,
    ];
}

/** What happens at this moment, in one sentence. */
export function happens({ stopping, waits_for: before, agents, doing, attempt }: Preparation): string {
    if (stopping) return 'It stops now.';
    if (before) return `It starts once ${before} is done. The checks of two at once would slow each other down.`;
    if (agents.length > 0 || !doing) {
        return attempt === 1
            ? 'Claude reads the code, its packages and its CI workflow.'
            : `Something didn’t pass, so Claude got back what was printed. It has three answers, and this is number ${attempt}.`;
    }
    if (doing === 'image') return 'Tollgate builds an image with the project’s packages. The first time takes longest.';
    if (doing === 'checks') return 'Tollgate runs the checks on the code as it is. All of them must pass.';
    return 'Tollgate runs the checks again with the code broken. At least one must notice.';
}

function Card({ organization, preparation }: { organization: number; preparation: Preparation }) {
    const { id, name, folder, code_host: host, host_repo: repo, at_work: atWork, problem, said } = preparation;
    const again =
        preparation.suggestion_id !== null
            ? { suggestion_id: preparation.suggestion_id }
            : {
                  host: folder === null && host ? host : 'local',
                  repo: folder ?? repo ?? '',
                  integration_id: preparation.integration_id,
              };
    const leave = () => router.delete(`/project-preparations/${id}`, { preserveScroll: true });
    return (
        <li className="@container overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
            <div className="p-4 sm:p-5">
                <div className="flex items-start gap-3">
                    <Logo service="claude" name="Claude Code" bare size="size-8" />
                    <div className="min-w-0 flex-1">
                        <h3 className="font-semibold break-words">{name}</h3>
                        <p className="flex min-w-0 items-center gap-1.5 text-sm text-muted">
                            {folder === null && host ? (
                                <Logo service={host} name={hostNames[host]} bare size="size-4" />
                            ) : (
                                <Icon name="folder" className="size-4 shrink-0" />
                            )}
                            <span className="truncate" title={folder ?? repo ?? ''}>
                                {folder ?? repo}
                            </span>
                        </p>
                    </div>
                    {atWork && (
                        <>
                            <span className="mt-2.5 text-sm whitespace-nowrap text-muted tabular-nums">
                                {lasting(preparation.since)}
                            </span>
                            <button
                                type="button"
                                disabled={preparation.stopping}
                                onClick={leave}
                                className="flex min-h-10 shrink-0 items-center gap-1.5 rounded-lg border border-rule px-3 text-sm hover:bg-paper disabled:opacity-60"
                            >
                                <Icon name="stop" />
                                Stop
                                <span className="sr-only"> {name}</span>
                            </button>
                        </>
                    )}
                </div>
                <div className="mt-5">
                    <Stepper items={preparationSteps(preparation)} />
                </div>
                {atWork ? (
                    <p className="mt-4 text-sm" aria-live="polite">
                        {happens(preparation)}
                    </p>
                ) : (
                    <div className="mt-4 space-y-3">
                        {problem && (
                            <p className="flex items-start gap-2 text-sm">
                                <Icon name="warning" className="mt-0.5 size-4 shrink-0 text-stop" />
                                <span className="min-w-0 break-words">{problem}</span>
                            </p>
                        )}
                        {said && (
                            <details className="text-sm">
                                <summary className="cursor-pointer text-sign">What Claude said last</summary>
                                <div className="mt-2 max-h-60 overflow-y-auto rounded-lg bg-paper px-3 py-2">
                                    <Said text={said} />
                                </div>
                            </details>
                        )}
                        <div className="flex flex-wrap items-start gap-2">
                            <LetClaude organization={organization} sent={again} says="Try again" />
                            <button
                                type="button"
                                onClick={leave}
                                className="min-h-10 rounded-lg px-3 text-sm font-medium text-muted hover:bg-paper hover:text-stop"
                            >
                                Leave it
                                <span className="sr-only"> {name}</span>
                            </button>
                        </div>
                    </div>
                )}
            </div>
            {atWork && !preparation.stopping && preparation.agents.length > 0 && <AtWork agents={preparation.agents} />}
        </li>
    );
}
