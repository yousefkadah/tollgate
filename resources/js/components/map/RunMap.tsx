import { Link } from '@inertiajs/react';
import { type ReactNode, useRef, useState } from 'react';

import { agentName } from '../agents';
import { headline, left } from '../checks/words';
import { Icon, type IconName } from '../icons';
import { doesNow } from '../ownComputer/words';
import { type StepperItem, Stepper } from '../progress';
import { useChoice } from '../projects/choice';
import { useWindow } from '../road/RoadBox';
import { OWN_COMPUTER, dollars } from '../rules/summary';
import { current } from '../takeHome/way';
import { TaskRoad } from '../task/TaskRoad';
import { Who } from '../task/Who';
import { type Card, castOf, isOver } from '../task/cast';
import { type Tale, endOf, taleOf } from '../task/moments';
import { useInSight, usePlay } from '../task/play';
import { type WhatIf, goesWell, whatIfs } from '../task/whatif';
import { tokens } from '../tokens';
import { FlatMap } from './FlatMap';
import { short } from './LoopScene';
import { Chip, type Tone } from './drawing';
import { type RuleKey, type Story, type Told, tell } from './story';

const toneStyles: Record<Tone, string> = {
    you: 'bg-amber text-ink',
    bad: 'bg-stop text-white',
    now: 'bg-tint text-sign',
    done: 'bg-good text-ink',
};

/** Where one run is now, who works on it, what happened on its way there, and the loop its rules set. */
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
    const { run, project, steps } = told;
    const { mark } = useChoice();
    const [big, setBig] = useState(false);
    const top = useRef<HTMLElement>(null);
    const card = useRef<HTMLDivElement>(null);
    useWindow(big, () => setBig(false));

    const cast = castOf(told);
    const tale = taleOf(told, cast);
    const stories = whatIfs(told, cast);
    const well = goesWell(told, cast);
    const shown = usePlay({
        told,
        cast,
        tale,
        stories: well ? [...stories, well] : stories,
        tell: (story, index) => (story ? whatItSays(told, story, index) : saysAt(told, patch, tale, index)),
    });
    const { story, moments, moment, index, last, words, playing, paused, over, member } = shown;
    const at = tale.moments[tale.here].step;
    /** The step the flat map shows. It knows no stories. */
    const flat = story ? at : moment.step;
    const pickStep = (step: number) => {
        shown.goTo({ step });
        // On a phone the steps are a column under the road.
        const box = top.current?.getBoundingClientRect();
        if (box && box.top < 0) top.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    };
    useInSight(card, big ? null : (member?.key ?? null));

    // The checks and the approval are for a team's whole change, not for one agent's part of it.
    const delivers = run.mode === 'build' && run.team_run_id === null;

    return (
        <section
            ref={top}
            aria-label="Progress"
            className={`@container overflow-hidden bg-white ${
                big
                    ? 'fixed inset-0 z-50 flex flex-col lg:grid lg:grid-cols-2 lg:grid-rows-[auto_minmax(0,1fr)_auto]'
                    : `mb-6 scroll-mt-20 rounded-2xl border shadow-sm ${
                          steps[at].state === 'failed' && run.status !== 'sent_back' ? 'border-stop/40' : 'border-rule'
                      }`
            }`}
        >
            <header
                className={`flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-4 sm:px-5 ${big ? 'py-3 lg:col-span-full' : 'pt-4'}`}
            >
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
            <ul className={`flex flex-wrap gap-2 px-4 py-3 sm:px-5 ${big ? 'hidden' : ''}`}>
                <Chip label={crewIs(told)} tone={agentTone(told)}>
                    {agentDoes(told)}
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
            <TaskRoad
                world={{
                    track: shown.track,
                    cast: shown.cast,
                    name: short(project.name),
                    agent: run.agent,
                    color: mark(project.id)?.color ?? '#4b5678',
                    host: project.code_host,
                    own: run.agent === OWN_COMPUTER,
                    gate: told.mayDecide ? 'Your gate' : 'The gate',
                }}
                doing={shown.doing}
                showing={shown.showing}
                over={over}
                picked={member?.key ?? null}
                onPick={shown.press}
                onRest={shown.rests}
                label={`The task’s road. ${words.title}. ${words.text}`}
                note={story && (story === well ? 'What comes next' : 'This didn’t happen')}
                big={big}
                onBig={setBig}
                instead={<FlatMap told={told} story={tell(steps[flat], told, patch)} index={flat} here={at} />}
            />
            <div
                className={`flex flex-col gap-x-6 gap-y-3 border-b border-rule px-4 py-3 sm:px-5 @4xl:flex-row ${
                    big ? 'lg:col-start-2 lg:row-start-3 lg:border-b-0 lg:border-l lg:pt-5' : '@4xl:items-center'
                }`}
            >
                <div className="flex shrink-0 flex-wrap gap-2">
                    {well && (
                        <MapButton icon="runs" pressed={story === well} onClick={() => shown.play(well.key)}>
                            {well.ask}
                        </MapButton>
                    )}
                    {playing && !story ? (
                        <MapButton icon="stop" onClick={() => shown.go(null)}>
                            Stop playing
                        </MapButton>
                    ) : (
                        tale.here > 0 && (
                            <MapButton icon="retry" onClick={() => shown.play(null)}>
                                Play from the start
                            </MapButton>
                        )
                    )}
                    {playing && (
                        <MapButton pressed={paused} onClick={() => shown.hold(!paused)}>
                            {paused ? 'Go on' : 'Pause'}
                        </MapButton>
                    )}
                </div>
                {stories.length > 0 && (
                    <div className="flex min-w-0 flex-col gap-x-3 gap-y-1.5 @xl:flex-row @xl:items-start">
                        <h2 id="what-if" className="shrink-0 text-sm font-medium @xl:leading-9">
                            What if
                        </h2>
                        <ul
                            aria-labelledby="what-if"
                            className="-mx-4 flex gap-1.5 overflow-x-auto px-4 pb-1 @xl:mx-0 @xl:flex-wrap @xl:px-0 @xl:pb-0"
                        >
                            {stories.map(({ key, ask }) => (
                                <li key={key} className="shrink-0">
                                    <button
                                        type="button"
                                        aria-pressed={story?.key === key}
                                        onClick={() => shown.play(key)}
                                        className={`flex h-9 items-center rounded-full border px-3 text-sm whitespace-nowrap ${
                                            story?.key === key
                                                ? 'border-sign bg-sign text-white'
                                                : 'border-rule bg-white hover:border-sign hover:text-sign'
                                        }`}
                                    >
                                        {ask}
                                    </button>
                                </li>
                            ))}
                        </ul>
                    </div>
                )}
            </div>
            <div className={big ? 'contents' : 'grid @3xl:grid-cols-2'}>
                <Now
                    words={words}
                    counts={story ? `${index + 1} of ${moments.length}` : `Step ${moment.step + 1} of ${steps.length}`}
                    before={index > 0 ? () => shown.go(index - 1) : null}
                    after={index < last ? () => shown.go(index + 1) : null}
                    end={
                        story
                            ? { says: 'Back to the run', go: () => shown.go(null) }
                            : index !== tale.here && !playing
                              ? { says: 'Go to where it is now', go: () => shown.go(null) }
                              : null
                    }
                    again={story && index === last && !playing ? () => shown.play(story.key) : null}
                    print={
                        story &&
                        (story === well
                            ? 'None of this has happened yet. It shows how this run goes on if nothing goes wrong.'
                            : 'None of this happened. It shows what this run’s rules would do.')
                    }
                    brief={big}
                />
                <div
                    ref={card}
                    className={`border-rule ${
                        big
                            ? // It lies over the road, below the buttons there.
                              `absolute inset-x-0 bottom-0 z-30 max-h-1/2 overflow-y-auto border-t bg-white shadow-lg lg:relative lg:col-span-full lg:row-start-2 lg:mt-16 lg:mr-3 lg:max-h-[calc(100%-4.75rem)] lg:w-104 lg:self-start lg:justify-self-end lg:rounded-xl lg:border ${member ? '' : 'hidden'}`
                            : `@3xl:border-l ${member ? 'order-first border-b @3xl:order-none @3xl:border-b-0' : 'border-t @3xl:border-t-0'}`
                    }`}
                >
                    {member ? (
                        <Who
                            member={member}
                            state={shown.doing.states[member.key] ?? member.state}
                            told={told}
                            cast={shown.cast}
                            over={over}
                            onClose={shown.close}
                            // What a story tells of an agent can be read nowhere.
                            onward={story ? undefined : (link) => <Onward {...link} />}
                        />
                    ) : (
                        <YourLoop told={told} on={words.rules} bad={words.tone === 'bad'} />
                    )}
                </div>
            </div>
            <div className={`border-t border-rule p-4 sm:p-5 ${big ? 'hidden' : ''}`}>
                <Stepper items={items} picked={story ? undefined : moment.step} onPick={pickStep} />
            </div>
        </section>
    );
}

/** What the page says of a moment of the run: of an earlier one, what happened then. */
function saysAt(told: Told, patch: string | null, { moments, here }: Tale, index: number): Story {
    const { step, words } = moments[index];
    const story = tell(told.steps[step], told, patch);
    if (index === here || !words) return story;
    const past = index < here;
    return {
        ...story,
        ...words,
        tag: past ? 'Done' : isOver(told) ? 'Not reached' : 'Not yet',
        tone: past ? 'done' : 'now',
        facts: [],
        note: undefined,
        action: undefined,
    };
}

/** What a story says of one of its moments. */
function whatItSays({ mayDecide }: Told, { key, moments }: WhatIf, index: number): Story {
    const moment = moments[index];
    const tones = endOf(moment).map((load) => load.tone);
    const tone: Tone = tones.includes('bad') ? 'bad' : tones.includes('you') ? 'you' : 'now';
    const tags: Record<Tone, string> = {
        bad: 'Turned back',
        you: mayDecide ? 'Your turn' : 'A person’s turn',
        now: key === 'well' ? 'Not yet' : 'What if',
        done: '',
    };
    return {
        at: 'agent',
        title: '',
        text: '',
        ...moment.words,
        tag: tags[tone],
        tone,
        facts: [],
        moving: [],
        rules: [],
    };
}

/** Where an agent's card leads: further down this page, or to a page of its own. */
function Onward({ href, says }: NonNullable<Card['link']>) {
    const look = 'mt-3 inline-flex min-h-9 items-center gap-1 text-sm font-medium text-sign hover:underline';
    const words = (
        <>
            {says}
            <Icon name="arrow" className="size-4" />
        </>
    );
    return href.startsWith('#') ? (
        <a href={href} className={look}>
            {words}
        </a>
    ) : (
        <Link href={href} className={look}>
            {words}
        </Link>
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

function waitsFor({ run, canApprove, approvedByYou, ownComputer, requester, steps, team, home }: Told): string {
    if (run.status === 'awaiting_plan') return team?.can_start ? 'You' : requester.name;
    if (run.status === 'awaiting_approval') return canApprove && !approvedByYou ? 'You' : 'Another person';
    // What a page started needs nobody.
    if (ownComputer?.claude?.at_work?.by === 'page') return 'Nobody';
    if (ownComputer) return ownComputer.yours ? 'You' : requester.name;
    if (steps.some((step) => step.key === 'merged' && step.state === 'current')) return 'The merge';
    // An approved change for a folder is its owner's to take home. Merging it can be a team's.
    const left = home ? current(home) : null;
    if (left === 'merged' && home?.remote) return 'The merge';
    if (left !== null) return requester.you ? 'You' : requester.name;
    return 'Nobody';
}

/** Who works on it. */
function crewIs({ run, team }: Told): string {
    if (!team) return `${agentName(run.agent)} is`;
    return team.led ? 'The team is' : 'The agents are';
}

function agentTone({ run, ownComputer, steps }: Told): Tone | undefined {
    if (steps.some((step) => ['agent', 'tests', 'plan'].includes(step.key) && step.state === 'failed')) return 'bad';
    if (run.status === 'rejected') return 'bad';
    return ownComputer?.yours && !ownComputer.opened ? 'you' : undefined;
}

function agentDoes({ run, steps, ownComputer, next }: Told): string {
    const { key, state } = steps.find((step) => ['current', 'failed'].includes(step.state)) ?? steps[steps.length - 1];
    if (run.status === 'queued') return 'Waiting to start';
    if (run.status === 'sent_back') return next ? `On attempt ${next.number}` : 'Sent back';
    if (key === 'sealed') return state === 'failed' ? 'Not started' : 'Getting ready';
    if (run.status === 'awaiting_plan') return 'Waiting for its plan’s start';
    if (key === 'plan' && state === 'current' && !ownComputer) return 'Planning';
    if (key === 'agent' || key === 'tests' || key === 'plan') {
        if (state === 'failed') return 'Stopped';
        if (ownComputer) return onTheirComputer(ownComputer);
        return key === 'tests' ? 'On the tests' : 'Working';
    }
    return run.status === 'rejected' ? 'Stopped' : 'Finished';
}

function onTheirComputer({ opened, begun, claude }: NonNullable<Told['ownComputer']>): string {
    const { at_work: working = null, stopped = null } = claude ?? {};
    if (working?.by === 'page') return working.agents.length === 1 ? doesNow(working.agents[0]) : 'Working';
    if (opened) return 'Open';
    return stopped || begun ? 'Stopped' : 'Not started yet';
}

/** The moment the road shows, in words, with what the journal recorded of it. */
function Now({
    words,
    counts,
    before,
    after,
    end,
    again,
    print,
    brief,
}: {
    words: Story;
    counts: string;
    before: (() => void) | null;
    after: (() => void) | null;
    end: { says: string; go: () => void } | null;
    again: (() => void) | null;
    /** What to know of a story: none of it happened. */
    print: string | null;
    /** Whether there is only room for what happens. */
    brief: boolean;
}) {
    return (
        <div className={`flex flex-col p-4 sm:p-5 ${brief ? 'lg:row-start-3' : ''}`}>
            <div className="flex items-center justify-between gap-3 text-xs text-muted">
                <span>{counts}</span>
                <span className={`rounded-full px-2.5 py-0.5 font-semibold ${toneStyles[words.tone]}`}>
                    {words.tag}
                </span>
            </div>
            <div aria-live="polite">
                <h2 className="mt-2 text-lg leading-snug font-semibold">{words.title}</h2>
                <p className="mt-1.5 max-w-prose text-sm break-words">{words.text}</p>
            </div>
            {print && <p className="mt-3 text-xs text-muted">{print}</p>}
            {!brief && words.facts.length > 0 && (
                <dl className="mt-3 text-sm">
                    {words.facts.map(([label, value]) => (
                        <div key={label} className="flex justify-between gap-3 border-t border-rule py-1.5">
                            <dt className="shrink-0 font-medium">{label}</dt>
                            <dd className="min-w-0 text-right break-words">{value}</dd>
                        </div>
                    ))}
                </dl>
            )}
            <div className="mt-3 flex flex-wrap gap-2">
                <Go says="The moment before" icon="back" go={before} />
                <Go says="The next moment" icon="next" go={after} />
                {again && (
                    <button
                        type="button"
                        onClick={again}
                        className="flex h-10 items-center gap-1.5 rounded-lg border border-rule px-3 text-sm hover:border-sign hover:text-sign"
                    >
                        <Icon name="retry" className="size-4" />
                        Play again
                    </button>
                )}
                {end ? (
                    <button
                        type="button"
                        onClick={end.go}
                        className="flex h-10 flex-1 items-center justify-center rounded-lg bg-sign px-3 text-sm font-medium whitespace-nowrap text-white hover:bg-sign-deep"
                    >
                        {end.says}
                    </button>
                ) : (
                    words.action
                )}
            </div>
        </div>
    );
}

function Go({ says, icon, go }: { says: string; icon: 'back' | 'next'; go: (() => void) | null }) {
    return (
        <button
            type="button"
            disabled={go === null}
            onClick={() => go?.()}
            aria-label={says}
            title={says}
            className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-rule hover:border-sign hover:text-sign disabled:opacity-40"
        >
            <Icon name="arrow" className={`size-4 ${icon === 'back' ? 'rotate-180' : ''}`} />
        </button>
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
        <div className="h-full bg-paper/40 p-4 sm:p-5">
            <h3 className="text-xs text-muted">
                {told.run.team_run_id === null ? 'The loop your rules set' : 'What your rules hold this part to'}
            </h3>
            {rules.length === 0 ? (
                <p className="mt-2 text-sm">This run’s rules can’t be read any more, so nobody can approve it.</p>
            ) : (
                <ul className="-mx-2 mt-1.5 grid gap-0.5 @xl:grid-cols-2 @3xl:grid-cols-1 @5xl:grid-cols-2">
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
