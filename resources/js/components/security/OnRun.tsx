import { Link } from '@inertiajs/react';

import CommandBox from '../CommandBox';
import { Section } from '../Layout';
import type { GoTo } from '../changes/Guide';
import { Text } from '../changes/Text';
import { Icon } from '../icons';
import { Logo, agentLogos } from '../logos';
import { ago } from '../progress';
import { agentLabels } from '../rules/summary';
import { TopicCard } from './Points';
import { NOT_CHECKED, type RunSecurity, type RunTopic, because, isOpen, points } from './types';

/** The open points of a run's check, and whether the check itself came to nothing. */
export function lookAt(security: RunSecurity | null) {
    const keys = security?.look_at ?? [];
    const all = security?.topics.flatMap((topic) => topic.points) ?? [];
    return {
        unchecked: keys.includes(NOT_CHECKED),
        open: all.filter((point) => isOpen(point) && keys.includes(point.key)),
    };
}

/** Why the run is about a list, and whether its agents knew. */
function why(topic: RunTopic, checked: boolean): string {
    const reasons = topic.found.map(because);
    const text = reasons.length > 0 ? `Here because ${reasons.join(', and ')}.` : topic.about;
    return topic.told || !checked ? text : `${text} The task didn’t say so, so its agent wasn’t told this list.`;
}

/** The security lists a run is about: what its agents were told, and what a check of the change found. */
export function SecurityOnRun({
    security,
    goTo,
    ready,
    over,
}: {
    security: RunSecurity | null;
    goTo: GoTo;
    /** Whether there is a change to check. */
    ready: boolean;
    /** Whether the run is over. */
    over: boolean;
}) {
    if (!security) return null;
    const { check, topics, wanted, command } = security;
    const { open } = lookAt(security);
    const failed = check?.why_not ?? null;
    return (
        <Section
            title="Security"
            id="security"
            aside={
                <Link href="/security" className="text-sm text-sign hover:underline">
                    All lists
                </Link>
            }
        >
            {check && !failed ? (
                <div
                    className={`mb-3 flex items-start gap-3 rounded-xl border px-4 py-3 text-sm ${
                        open.length > 0 ? 'border-amber/60 bg-amber/10' : 'border-sign/30 bg-tint'
                    }`}
                >
                    <span
                        aria-hidden="true"
                        className={`flex size-8 shrink-0 items-center justify-center rounded-full ${
                            open.length > 0 ? 'bg-amber text-ink' : 'bg-sign text-white'
                        }`}
                    >
                        <Icon name={open.length > 0 ? 'guard' : 'check'} className="size-4" />
                    </span>
                    <div className="min-w-0">
                        <p className="font-medium">
                            {open.length > 0
                                ? over
                                    ? `${points(open.length)} ${open.length === 1 ? 'was' : 'were'} left open`
                                    : `${points(open.length)} to look at before you approve`
                                : 'Every point is met, or not about this change'}
                        </p>
                        {check.summary && (
                            <p className="mt-0.5 break-words">
                                <Text text={check.summary} />
                            </p>
                        )}
                        <div className="mt-1 flex items-start gap-1.5 text-xs text-muted">
                            {check.by && agentLogos[check.by] && (
                                <span className="mt-px shrink-0">
                                    <Logo service={agentLogos[check.by]} name={check.by} bare size="size-3.5" />
                                </span>
                            )}
                            <p className="min-w-0">
                                Checked {check.at && `${ago(check.at)} `}by{' '}
                                {check.by ? (agentLabels[check.by] ?? check.by) : 'an agent'}. An agent can be wrong, so
                                this is no security test.
                            </p>
                        </div>
                    </div>
                </div>
            ) : (
                <Unchecked
                    whyNot={failed}
                    counts={check?.counts ?? false}
                    command={command}
                    wanted={wanted}
                    ready={ready}
                    over={over}
                />
            )}
            <div className="space-y-3">
                {topics.map((topic) => (
                    <TopicCard key={topic.key} topic={topic} says={why(topic, ready)} goTo={goTo} />
                ))}
            </div>
        </Section>
    );
}

/** What there is instead of a check: who comes to it, how to get one, or that nobody did. */
function Unchecked({
    whyNot,
    counts,
    command,
    wanted,
    ready,
    over,
}: {
    whyNot: string | null;
    counts: boolean;
    command: string | null;
    wanted: boolean;
    ready: boolean;
    over: boolean;
}) {
    if (command) {
        return (
            <div className="mb-3 rounded-xl border border-rule bg-white p-4 shadow-sm">
                <h3 className="flex items-center gap-2 font-medium">
                    <Logo service="claude" name="Claude Code" bare size="size-5" />
                    Have Claude check this change
                </h3>
                <p className="mt-1 mb-3 text-sm text-muted">
                    {whyNot && <>The last try gave no answer: {whyNot}. </>}
                    Run this in your terminal. Claude goes through each point and shows you what is still open. It can
                    only read the change, and it uses a little of your plan.
                </p>
                <CommandBox command={command} />
            </div>
        );
    }
    if (whyNot && counts) {
        return (
            <p className="mb-3 flex items-start gap-3 rounded-xl border border-amber/60 bg-amber/10 px-4 py-3 text-sm">
                <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                <span>
                    <span className="font-medium">The check gave no answer: {whyNot}.</span> Go through the points
                    yourself before you approve.
                </span>
            </p>
        );
    }
    if (over && !ready) return null;
    return (
        <p className="mb-3 flex items-start gap-2 text-sm text-muted">
            <Icon name="guard" className="mt-0.5 size-4 shrink-0 text-sign" />
            {!ready
                ? wanted
                    ? 'The agent works with this list. Another agent then checks the change against it.'
                    : 'The agent works with this list. You see the points again before you approve.'
                : wanted && !over
                  ? 'Another agent goes through these points now.'
                  : 'Nobody checked the change against these points, so look at them yourself. Your rules can name an agent that does.'}
        </p>
    );
}

/** The open points as boxes to tick: nobody approves without having looked at each. */
export function Looks({ security, error }: { security: RunSecurity | null; error?: string }) {
    const { unchecked, open } = lookAt(security);
    if (!unchecked && open.length === 0) return null;
    return (
        <fieldset className="basis-full rounded-lg border border-amber/60 bg-amber/10 p-3 text-sm">
            <legend className="sr-only">Security points you looked at</legend>
            <p className="font-medium">
                {unchecked
                    ? 'Nobody could check the security of this change'
                    : 'Look at what the security check left open'}
            </p>
            <div className="mt-1">
                {unchecked && <Tick value={NOT_CHECKED}>I went through the security points above myself</Tick>}
                {open.map((point) => (
                    <Tick key={point.key} value={point.key}>
                        <Text text={point.title} />
                    </Tick>
                ))}
            </div>
            <a href="#security" className="mt-1 inline-block text-xs text-sign hover:underline">
                Read them again
            </a>
            {error && (
                <p role="alert" className="mt-1 text-stop">
                    {error}
                </p>
            )}
        </fieldset>
    );
}

function Tick({ value, children }: { value: string; children: React.ReactNode }) {
    return (
        <label className="flex min-h-9 cursor-pointer items-center gap-2.5 py-1">
            <input type="checkbox" name="looked_at[]" value={value} required className="size-4 shrink-0" />
            <span className="min-w-0 break-words">{children}</span>
        </label>
    );
}
