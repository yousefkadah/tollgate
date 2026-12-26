import { type ReactNode, useEffect, useRef, useState } from 'react';

import { headline, left } from '../checks/words';
import { Icon, type IconName } from '../icons';
import { type StepperItem, Stepper } from '../progress';
import { OWN_COMPUTER, dollars } from '../rules/summary';
import { tokens } from '../tokens';
import { LoopScene, type LoopWay, type Place, hostNames, places, short } from './LoopScene';
import { Chip, Floor, Held, Legend, Note, type PathState, Pin, type Tone } from './drawing';
import { current } from '../takeHome/way';
import { type RuleKey, type Story, type Told, agentName, agentShort, tell } from './story';

/** How long each step shows when the run is played from its start. */
const PLAY_MS = 2800;

const pinUp: Record<Place, number> = {
    project: 66,
    model: 66,
    agent: 126,
    gate: 156,
    checks: 100,
    you: 122,
    host: 66,
};

const noteAt: Partial<Record<Place, [number, number]>> = { gate: [664, -24], checks: [838, 46] };

/** The way each step takes the run, drawn as gone once the step is done. */
const wayOf: Record<string, LoopWay> = {
    sealed: 'seal',
    agent: 'talk',
    scope: 'patch',
    verified: 'through',
    delivered: 'ship',
};

const toneStyles: Record<Tone, string> = {
    you: 'bg-amber text-ink',
    bad: 'bg-stop text-white',
    now: 'bg-tint text-sign',
    done: 'bg-good text-ink',
};

/** Where one run is now, what happened on its way there, and the loop its rules set. */
export function RunMap({
    told,
    patch,
    items,
    attempts,
    live,
    heading,
}: {
    told: Told;
    patch: string | null;
    /** The run's steps as the stepper shows them. */
    items: StepperItem[];
    attempts: { max: number };
    live: boolean;
    heading: string;
}) {
    const { run, steps } = told;
    const stopped = steps.findIndex((step) => step.state === 'current' || step.state === 'failed');
    const here = stopped === -1 ? steps.length - 1 : stopped;
    const [picked, setPicked] = useState<number | null>(null);
    const [playing, setPlaying] = useState(false);
    const [paused, setPaused] = useState(false);
    const top = useRef<HTMLElement>(null);
    const index = Math.min(picked ?? here, steps.length - 1);

    useEffect(() => {
        if (!playing || paused) return;
        const timer = setTimeout(() => {
            if (index < here) {
                setPicked(index + 1);
            } else {
                setPicked(null);
                setPlaying(false);
            }
        }, PLAY_MS);
        return () => clearTimeout(timer);
    }, [playing, paused, index, here]);

    const go = (to: number | null) => {
        setPlaying(false);
        setPicked(to === here ? null : to);
    };
    const pick = (to: number) => {
        go(to);
        // On a phone the steps are a column under the map.
        const box = top.current?.getBoundingClientRect();
        if (box && box.top < 0) top.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    };

    const story = tell(steps[index], told, patch);
    const sentBack = run.status === 'sent_back' && index === here;
    // The checks and the approval are for a team's whole change, not for one agent's part of it.
    const part = run.team_run_id !== null;
    const delivers = run.mode === 'build' && !part;
    const checked = run.mode !== 'analyze' && !part;
    const own = run.agent === OWN_COMPUTER;
    const waitedFor = story.at === 'you' && story.tone === 'you' && !sentBack;

    const paths: Partial<Record<LoopWay, PathState>> = {};
    steps.slice(0, index).forEach((step) => {
        if (step.state === 'done' && wayOf[step.key]) paths[wayOf[step.key]] = 'passed';
    });
    if (steps[index].state === 'done' && wayOf[steps[index].key]) paths[wayOf[steps[index].key]] = 'passed';
    const reachedPerson = steps.slice(0, index + 1).some((step) => step.key === 'approved' && step.state !== 'waiting');
    if (reachedPerson) paths.result = 'passed';
    if (run.attempt > 1) paths.back = 'passed';
    // A run that ended lies still, unless someone looks back at how a step went.
    const ended = index === here && steps[here].state !== 'current' && !sentBack;
    const moving = steps[index].state === 'waiting' ? [] : story.moving;
    for (const { way } of moving)
        paths[way] = story.tone === 'bad' ? 'bad' : story.tone === 'you' || way === 'back' ? 'you' : 'on';
    if (ended && story.tone !== 'bad') for (const { way } of moving) paths[way] = 'passed';
    const gateShut = steps[index].key === 'scope' && story.tone === 'bad';
    if (gateShut) paths.patch = 'bad';

    const at = (key: string) => steps.findIndex((step) => step.key === key);
    const beyond = (key: string) => at(key) !== -1 && at(key) < index && steps[at(key)].state === 'done';
    const on = (key: string) => steps[index].key === key;
    const checksOn = on('verified') || story.at === 'checks';

    return (
        <section
            ref={top}
            aria-label="Progress"
            className={`@container mb-6 scroll-mt-20 overflow-hidden rounded-2xl border bg-white shadow-sm ${
                steps[here].state === 'failed' && run.status !== 'sent_back' ? 'border-stop/40' : 'border-rule'
            }`}
        >
            <header className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-4 pt-4 sm:px-5">
                <p className="font-semibold">{heading}</p>
                {live && (
                    <span className="flex items-center gap-1.5 text-xs text-muted">
                        <span className="relative flex size-2">
                            <span className="absolute inline-flex size-full animate-ping rounded-full bg-sign opacity-60" />
                            <span className="relative inline-flex size-2 rounded-full bg-sign" />
                        </span>
                        Updating live
                    </span>
                )}
            </header>
            <div className="grid @4xl:grid-cols-[minmax(0,1fr)_19rem]">
                <div className="min-w-0">
                    <ul className="flex flex-wrap gap-2 px-4 pt-3 pb-2 sm:px-5 sm:pb-0">
                        <Chip label={crewIs(told)} tone={agentTone(told)}>
                            {agentDoes(told, steps[here].key, steps[here].state)}
                        </Chip>
                        {delivers && (
                            <Chip label="Your loop">
                                Attempt {run.attempt} of {Math.max(attempts.max, run.attempt)}
                            </Chip>
                        )}
                        {told.checking ? (
                            <Chip
                                label={headline(told.checking)}
                                tone={told.checking.silent_seconds === null ? undefined : 'you'}
                            >
                                {left(told.checking)}
                            </Chip>
                        ) : (
                            <Chip label="Waiting for" tone={waitsFor(told) === 'You' ? 'you' : undefined}>
                                {waitsFor(told)}
                            </Chip>
                        )}
                    </ul>
                    <Floor label={`${story.title}. ${story.text}`} focus={places[story.at]} paused={paused}>
                        <LoopScene
                            names={{
                                project: short(told.project.name),
                                agent: told.team ? (told.team.led ? 'Your team' : 'Two agents') : agentShort(run.agent),
                                person: person(told),
                                host: hostNames[told.project.code_host],
                            }}
                            room={own ? (told.requester.you ? 'Your computer' : 'Their computer') : 'Sandbox'}
                            hostSign={told.project.code_host === 'local' ? 'folder' : 'request'}
                            checked={checked}
                            delivers={delivers}
                            lit={{ [story.at]: story.tone }}
                            paths={paths}
                            moving={ended ? [] : moving}
                            agent={
                                (on('agent') || on('tests') || on('plan')) && story.tone === 'bad'
                                    ? 'bad'
                                    : (on('agent') || on('tests') || (on('plan') && story.tone !== 'you')) &&
                                        steps[index].state !== 'waiting'
                                      ? 'work'
                                      : 'rest'
                            }
                            crew={on('plan') ? 1 : told.team?.plan?.parts.length}
                            wall={
                                run.tests_first && !part && !on('plan')
                                    ? beyond('tests')
                                        ? 'shut'
                                        : 'open'
                                    : undefined
                            }
                            waitedFor={waitedFor}
                            gate={
                                gateShut
                                    ? 'bad'
                                    : (on('scope') && steps[index].state === 'done') || beyond('scope')
                                      ? 'open'
                                      : 'idle'
                            }
                            checks={
                                beyond('verified') && !checksOn
                                    ? 'passed'
                                    : !checksOn || steps[index].state === 'waiting'
                                      ? 'off'
                                      : story.tone === 'bad'
                                        ? 'bad'
                                        : story.tone === 'done'
                                          ? 'passed'
                                          : 'busy'
                            }
                            centre={
                                delivers
                                    ? {
                                          title: `Attempt ${sentBack && told.next ? told.next.number : run.attempt}`,
                                          note: 'of your loop',
                                          again: sentBack,
                                      }
                                    : null
                            }
                        >
                            {gateShut && <Held at={[-6, -1.6]} kind="change" />}
                            <Pin at={places[story.at]} up={pinUp[story.at]} tone={story.tone} />
                            {story.note && noteAt[story.at] && (
                                <Note x={noteAt[story.at]![0]} y={noteAt[story.at]![1]} {...story.note} />
                            )}
                        </LoopScene>
                    </Floor>
                    <div className="flex flex-wrap items-center justify-between gap-3 px-4 pt-3 pb-4 sm:px-5 sm:pt-0">
                        <Legend
                            kinds={
                                delivers
                                    ? ['copy', 'change', 'talk', 'result', 'note']
                                    : ['copy', 'change', 'talk', 'result']
                            }
                        />
                        <div className="ml-auto flex gap-2">
                            {here > 0 && (
                                <MapButton
                                    icon="retry"
                                    onClick={() => {
                                        setPaused(false);
                                        setPicked(0);
                                        setPlaying(true);
                                    }}
                                >
                                    Play from the start
                                </MapButton>
                            )}
                            <MapButton pressed={paused} onClick={() => setPaused(!paused)}>
                                {paused ? 'Move' : 'Pause'}
                            </MapButton>
                        </div>
                    </div>
                </div>
                <div className="flex flex-col border-t border-rule @4xl:border-t-0 @4xl:border-l">
                    <Now story={story} index={index} of={steps.length} here={here} go={go} playing={playing} />
                    <YourLoop told={told} on={story.rules} bad={story.tone === 'bad'} />
                </div>
            </div>
            <div className="border-t border-rule p-4 sm:p-5">
                <Stepper items={items} picked={index} onPick={pick} />
            </div>
        </section>
    );
}

export function MapButton({
    icon,
    pressed,
    onClick,
    children,
}: {
    icon?: IconName;
    pressed?: boolean;
    onClick: () => void;
    children: ReactNode;
}) {
    return (
        <button
            type="button"
            onClick={onClick}
            aria-pressed={pressed}
            className="flex h-9 items-center gap-1.5 rounded-lg border border-rule bg-white px-3 text-sm hover:border-sign hover:text-sign"
        >
            {icon && <Icon name={icon} className="size-4" />}
            {children}
        </button>
    );
}

/** The person at the end of the loop: this one, when the decision is or was theirs. */
function person({ run, approvers, canApprove, approvedByYou, requester, loopRules }: Told): string {
    // An analysis has nothing to approve: its findings go to whoever asked.
    if (run.mode === 'analyze') return requester.you ? 'You' : short(requester.name.split(' ')[0], 14);
    if (canApprove || approvedByYou) return 'You';
    if (approvers.length > 0) return short(approvers[0].split(' ')[0], 14);
    if (run.status === 'awaiting_approval') return 'A colleague';
    return requester.you && loopRules?.requester_may_approve ? 'You' : 'A person';
}

function waitsFor({ run, canApprove, approvedByYou, ownComputer, requester, steps, team, home }: Told): string {
    if (run.status === 'awaiting_plan') return team?.can_start ? 'You' : requester.name;
    if (run.status === 'awaiting_approval') return canApprove && !approvedByYou ? 'You' : 'Another person';
    if (ownComputer) return ownComputer.yours ? 'You' : requester.name;
    if (steps.some((step) => step.key === 'merged' && step.state === 'current')) return 'The merge';
    // An approved change for a folder is its owner's to take home. Merging it can be a team's.
    const left = home ? current(home) : null;
    if (left === 'merged' && home?.remote) return 'The merge';
    if (left !== null) return requester.you ? 'You' : requester.name;
    return 'Nobody';
}

/** Who the map says is at work. */
function crewIs({ run, team }: Told): string {
    if (!team) return `${agentName(run.agent)} is`;
    return team.led ? 'The team is' : 'The agents are';
}

function agentTone({ run, ownComputer, steps }: Told): Tone | undefined {
    if (steps.some((step) => ['agent', 'tests', 'plan'].includes(step.key) && step.state === 'failed')) return 'bad';
    if (run.status === 'rejected') return 'bad';
    return ownComputer?.yours && !ownComputer.opened ? 'you' : undefined;
}

function agentDoes({ run, ownComputer, next }: Told, key: string, state: string): string {
    if (run.status === 'queued') return 'Waiting to start';
    if (run.status === 'sent_back') return next ? `On attempt ${next.number}` : 'Sent back';
    if (key === 'sealed') return state === 'failed' ? 'Not started' : 'Getting ready';
    if (run.status === 'awaiting_plan') return 'Waiting for its plan’s start';
    if (key === 'plan' && state === 'current' && !ownComputer) return 'Planning';
    if (key === 'agent' || key === 'tests' || key === 'plan') {
        if (state === 'failed') return 'Stopped';
        if (ownComputer) return ownComputer.opened ? 'Open' : 'Not open yet';
        return key === 'tests' ? 'On the tests' : 'Working';
    }
    return run.status === 'rejected' ? 'Stopped' : 'Finished';
}

/** The step the map shows, in words, with what the journal recorded of it. */
function Now({
    story,
    index,
    of,
    here,
    playing,
    go,
}: {
    story: Story;
    index: number;
    of: number;
    here: number;
    playing: boolean;
    go: (to: number | null) => void;
}) {
    const looking = index !== here;
    return (
        <div className="p-4 sm:p-5">
            <div className="flex items-center justify-between gap-3 text-xs text-muted">
                <span>
                    Step {index + 1} of {of}
                </span>
                <span className={`rounded-full px-2.5 py-0.5 font-semibold ${toneStyles[story.tone]}`}>
                    {story.tag}
                </span>
            </div>
            <div aria-live="polite">
                <h2 className="mt-2 text-lg leading-snug font-semibold">{story.title}</h2>
                <p className="mt-1.5 text-sm break-words">{story.text}</p>
            </div>
            {story.facts.length > 0 && (
                <dl className="mt-3 text-sm">
                    {story.facts.map(([label, value]) => (
                        <div key={label} className="flex justify-between gap-3 border-t border-rule py-1.5">
                            <dt className="shrink-0 font-medium">{label}</dt>
                            <dd className="min-w-0 text-right break-words">{value}</dd>
                        </div>
                    ))}
                </dl>
            )}
            <div className="mt-3 flex gap-2">
                <button
                    type="button"
                    disabled={index === 0}
                    onClick={() => go(index - 1)}
                    className="flex h-10 items-center rounded-lg border border-rule px-3 text-sm hover:border-sign hover:text-sign disabled:opacity-40"
                >
                    ← Back
                </button>
                {looking && !playing ? (
                    <button
                        type="button"
                        onClick={() => go(null)}
                        className="flex h-10 flex-1 items-center justify-center rounded-lg bg-sign px-3 text-sm font-medium text-white hover:bg-sign-deep"
                    >
                        Go to where it is now
                    </button>
                ) : (
                    story.action
                )}
            </div>
        </div>
    );
}

interface Rule {
    key: RuleKey;
    icon: IconName;
    title: string;
    note: string;
}

const listed = (names: string[], most: number) => {
    const shown = names.slice(0, most);
    const rest = names.length - shown.length;
    if (rest > 0) return `${shown.join(', ')} and ${rest} more`;
    return shown.length > 1 ? `${shown.slice(0, -1).join(', ')} and ${shown[shown.length - 1]}` : (shown[0] ?? '');
};

/** Paths Tollgate protects whatever the rules say. */
const always = ['.git/**', '.tollgate/**'];

function rulesOf({ run, loopRules, week, requester, approvals }: Told): Rule[] {
    if (!loopRules) return [];
    const own = loopRules.protected.filter((path) => !always.includes(path));
    const rules: Rule[] = [
        {
            key: 'protected',
            icon: 'guard',
            title: own.length > 0 ? `Never touches ${listed(own, 2)}` : 'Protects only .git and .tollgate',
            note:
                loopRules.max_changed_files === null
                    ? 'Checked at the gate'
                    : `Checked at the gate, with at most ${loopRules.max_changed_files} changed files`,
        },
    ];
    if (run.submodules?.length) {
        rules.push({
            key: 'links',
            icon: 'chain',
            title: 'Leaves links to other repositories alone',
            note: 'Checked at the gate',
        });
    }
    const part = run.team_run_id !== null;
    if (run.mode !== 'analyze' && !part) {
        rules.push({
            key: 'checks',
            icon: 'check',
            title: loopRules.checks.length > 0 ? `Passes ${listed(loopRules.checks, 3)}` : 'No check is asked for',
            note: loopRules.checks.length > 0 ? 'Run in the clean room' : 'Nothing tests the change',
        });
    }
    if (run.mode === 'build' && !part) {
        if (loopRules.reviewers.length > 0) {
            rules.push({
                key: 'reviewers',
                icon: 'analyze',
                title: `Read by ${listed(loopRules.reviewers, 2)}`,
                note: 'AI reviewers, after the checks pass',
            });
        }
        const need = approvals?.need ?? 1;
        rules.push({
            key: 'approval',
            icon: 'people',
            title: need > 1 ? `${need} approvals` : 'One approval at least',
            note: loopRules.requester_may_approve
                ? requester.you
                    ? 'Yours counts, though you started the run'
                    : 'Whoever started the run may give it'
                : requester.you
                  ? 'From someone else, because you started the run'
                  : 'Never from whoever started the run',
        });
        rules.push({
            key: 'attempts',
            icon: 'retry',
            title: loopRules.attempts === 1 ? 'One attempt' : `Up to ${loopRules.attempts} attempts`,
            note: loopRules.retries_checks
                ? `This is attempt ${run.attempt}. A failed check is tried again by itself`
                : `This is attempt ${run.attempt}`,
        });
    }
    if (week && week.limit_percent !== null) {
        rules.push({
            key: 'limit',
            icon: 'gauge',
            title: `${week.limit_percent}% of your Claude week`,
            note: 'Tollgate opens Claude Code no further than that',
        });
    } else if (run.plan_token_limit !== null) {
        rules.push({
            key: 'limit',
            icon: 'gauge',
            title: `${tokens(run.plan_token_limit)} tokens at most`,
            note: 'Of a ChatGPT plan',
        });
    } else if (run.budget_reserved_cents > 0) {
        rules.push({
            key: 'limit',
            icon: 'cost',
            title: `${dollars(run.budget_reserved_cents)} at most`,
            note: 'The agent stops there',
        });
    }
    return rules;
}

/** What the rules in force make of this run's loop, with the ones the step is about marked. */
function YourLoop({ told, on, bad }: { told: Told; on: RuleKey[]; bad: boolean }) {
    const rules = rulesOf(told);
    return (
        <div className="border-t border-rule bg-paper/40 p-4 sm:p-5 @4xl:flex-1">
            <h3 className="text-xs text-muted">
                {told.run.team_run_id === null ? 'The loop your rules set' : 'What your rules hold this part to'}
            </h3>
            {rules.length === 0 ? (
                <p className="mt-2 text-sm">This run’s rules can’t be read any more, so nobody can approve it.</p>
            ) : (
                <ul className="mt-1.5 -mx-2 grid gap-0.5 @xl:grid-cols-2 @4xl:grid-cols-1">
                    {rules.map((rule) => {
                        const marked = on.includes(rule.key);
                        return (
                            <li
                                key={rule.key}
                                className={`flex items-start gap-2.5 rounded-lg px-2 py-1.5 text-sm transition-colors ${
                                    marked ? (bad ? 'bg-stop/10' : 'bg-tint') : ''
                                }`}
                            >
                                <Icon
                                    name={rule.icon}
                                    className={`mt-0.5 size-4 shrink-0 ${marked && bad ? 'text-stop' : 'text-sign'}`}
                                />
                                <span className="min-w-0">
                                    <span className="block break-words">{rule.title}</span>
                                    <span className="block text-xs text-muted">{rule.note}</span>
                                </span>
                            </li>
                        );
                    })}
                </ul>
            )}
        </div>
    );
}
