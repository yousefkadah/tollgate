import type { ReactNode } from 'react';

import type { PartState, PlannedPart, TeamPart, TestsAlone } from '../../types';
import { Icon, type IconName } from '../icons';
import { Logo, agentLogos } from '../logos';
import { lasting } from '../map/LoopScene';
import { agentName } from '../map/story';
import { type Drawn, type Mark, isDone, stepsOf } from './scenes';

/** How a way between two places stands. */
type Way = 'idle' | 'on' | 'passed' | 'bad';

const strokes: Record<Way, string> = {
    idle: 'stroke-rule',
    on: 'map-flow stroke-live',
    passed: 'stroke-sign',
    bad: 'stroke-stop',
};

const wayInto: Record<PartState, Way> = {
    later: 'idle',
    waiting: 'on',
    working: 'on',
    done: 'passed',
    kept: 'passed',
    failed: 'bad',
    stopped: 'idle',
};

const after = (mark: Mark): Way => (mark === 'done' ? 'passed' : mark === 'bad' ? 'bad' : 'idle');
const into = (mark: Mark): Way => (mark === 'idle' ? 'idle' : mark === 'bad' ? 'bad' : 'passed');

/**
 * The ways between one place and the agents beside it, which stand at equal distances. On a narrow
 * screen everything is one column, so it is a single line.
 */
function Ways({ ways, joining = false }: { ways: Way[]; joining?: boolean }) {
    const strongest = (['bad', 'on', 'passed', 'idle'] as const).find((way) => ways.includes(way)) ?? 'idle';
    const drawn = (way: Way, d: string, key: number) => (
        <path
            key={key}
            d={d}
            fill="none"
            strokeWidth={way === 'idle' ? 2 : 3}
            strokeDasharray={way === 'on' ? '6 5' : undefined}
            strokeLinecap="round"
            vectorEffect="non-scaling-stroke"
            className={strokes[way]}
        />
    );
    // The ways already gone are drawn over the others where they meet.
    const order = ways
        .map((way, index) => ({ way, index }))
        .sort((a, b) => Number(a.way !== 'idle') - Number(b.way !== 'idle'));
    return (
        <li aria-hidden="true" className="flex shrink-0 pl-4.5 @3xl:self-stretch @3xl:pl-0">
            <svg viewBox="0 0 4 100" preserveAspectRatio="none" className="h-6 w-1 @3xl:hidden">
                {drawn(strongest, 'M2 0 V100', 0)}
            </svg>
            <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="hidden h-full w-5 @3xl:block @5xl:w-9">
                {order.map(({ way, index }) => {
                    const y = ((index + 0.5) / ways.length) * 100;
                    const d = joining ? `M0 ${y} C55 ${y} 45 50 100 50` : `M0 50 C55 50 45 ${y} 100 ${y}`;
                    return drawn(way, d, index);
                })}
            </svg>
        </li>
    );
}

const circles: Record<Mark, string> = {
    idle: 'border-2 border-rule bg-white text-muted',
    now: 'border-2 border-live bg-white text-live-deep',
    you: 'border-2 border-amber bg-amber text-ink',
    done: 'border-2 border-sign bg-sign text-white',
    bad: 'border-2 border-stop bg-stop text-white',
};

const spoken: Record<Mark, string> = {
    idle: 'not reached',
    now: 'at work',
    you: 'waits for a person',
    done: 'done',
    bad: 'stopped here',
};

function Circle({ mark, icon, size = 'size-10' }: { mark: Mark; icon: ReactNode; size?: string }) {
    return (
        <span
            className={`relative flex shrink-0 items-center justify-center rounded-full transition-colors duration-500 ${size} ${circles[mark]}`}
        >
            {mark === 'bad' ? <Icon name="stop" className="size-1/2" /> : icon}
            {(mark === 'now' || mark === 'you') && (
                <span
                    className={`absolute inset-0 rounded-full border-2 opacity-50 motion-safe:animate-ping ${mark === 'you' ? 'border-amber' : 'border-live'}`}
                />
            )}
        </span>
    );
}

/** A place the whole task goes through, with its name and a word on it. */
function Station({ mark, icon, name, note }: { mark: Mark; icon: ReactNode; name: string; note: string }) {
    return (
        <li className="flex shrink-0 items-center gap-3 @3xl:grid @3xl:w-16 @3xl:grid-rows-[1fr_auto_1fr] @3xl:justify-items-center @3xl:gap-0 @3xl:text-center @5xl:w-20">
            {/* As much above the circle as below it, so that the ways meet its middle. */}
            <span className="hidden @3xl:block" />
            <Circle mark={mark} icon={icon} />
            <span className="min-w-0 self-start @3xl:pt-1.5">
                <span className="block text-sm font-medium">{name}</span>
                <span className="block text-xs text-muted">{note}</span>
                <span className="sr-only">: {spoken[mark]}</span>
            </span>
        </li>
    );
}

/** A small place on the way, which only its state needs to say something about. */
function Joint({ mark, icon, says }: { mark: Mark; icon: IconName; says: string }) {
    return (
        <li className="flex shrink-0 pl-1.5 @3xl:self-center @3xl:pl-0" title={says}>
            <Circle mark={mark} icon={<Icon name={icon} className="size-3.5" />} size="size-7" />
            <span className="sr-only">
                {says}: {spoken[mark]}
            </span>
        </li>
    );
}

/**
 * What stands between whoever writes the tests and whoever writes the code: a wall with a lock
 * on it, shut once the tests are there, and what the checks say of them without the code.
 */
function Wall({ mark, tests }: { mark: Mark; tests: TestsAlone['state'] | null }) {
    const shut = mark === 'done';
    const [note, tone] = shut && tests ? tried[tests] : [shut ? 'Nobody changes them now' : 'Keeps them apart', ''];
    const wall = `h-7 ${shut ? 'w-1 rounded-full bg-sign' : 'w-0 border-l-2 border-dashed border-muted/50'}`;
    return (
        <li className="flex shrink-0 items-center gap-3 @3xl:grid @3xl:w-20 @3xl:grid-rows-[1fr_auto_1fr] @3xl:justify-items-center @3xl:gap-0 @3xl:text-center">
            <span className={`hidden self-end @3xl:block ${wall}`} />
            <span
                className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-lg transition-colors duration-500 ${
                    shut ? 'bg-sign text-white' : 'border-2 border-dashed border-rule bg-white text-muted'
                }`}
            >
                <Icon name="lock" className="size-5" />
            </span>
            <span className="min-w-0 self-start">
                <span className={`mx-auto mb-1 hidden @3xl:block ${wall}`} />
                <span className="block text-sm font-medium">
                    {shut ? (tests === 'none' ? 'No new tests' : 'Tests locked') : 'The wall'}
                </span>
                <span className={`block text-xs ${tone || 'text-muted'}`}>{note}</span>
            </span>
        </li>
    );
}

const tried: Record<TestsAlone['state'], [string, string]> = {
    none: ['The old ones stay locked', 'text-muted'],
    trying: ['Being tried', 'font-medium text-live-deep'],
    asks: ['Fail without the code', 'font-medium text-sign'],
    nothing: ['Pass without the code', 'font-medium text-ink'],
    unclear: ['Didn’t finish', 'text-muted'],
    untried: ['Not tried', 'text-muted'],
};

const lanes: Record<PartState, string> = {
    later: 'border-dashed border-rule bg-white',
    waiting: 'border-live/60 bg-white',
    working: 'border-live bg-live/10',
    done: 'border-sign/40 bg-tint/60',
    kept: 'border-sign/40 bg-tint/60',
    failed: 'border-stop bg-stop/5',
    stopped: 'border-rule bg-paper/60',
};

const faces: Record<PartState, string> = {
    later: 'opacity-50 grayscale',
    waiting: '',
    working: 'map-bob',
    done: '',
    kept: '',
    failed: '',
    stopped: 'opacity-50 grayscale',
};

/** Where one agent is, in a few words. */
export function partSays(
    part: PlannedPart & Partial<TeamPart>,
    state: PartState,
    own: boolean,
    /** Whether it is the first after a test writer. */
    after = false,
): string {
    switch (state) {
        case 'later':
            return part.tests
                ? 'Goes first'
                : after
                  ? 'Waits for the tests'
                  : part.step === 1
                    ? 'Starts with the plan'
                    : `Waits for step ${part.step - 1}`;
        case 'waiting':
            return own ? 'Not open yet' : 'Waits for a worker';
        case 'working':
            return part.since && part.state === 'working' ? `Working for ${lasting(part.since)}` : 'Working';
        case 'done':
            return part.files == null
                ? 'Done'
                : part.files === 0
                  ? 'Done, changed nothing'
                  : `Done, ${part.files} ${part.files === 1 ? 'file' : 'files'}`;
        case 'kept':
            return 'As they were last time';
        case 'failed':
            return 'Didn’t work out';
        case 'stopped':
            return 'Stopped';
    }
}

const stateIcons: Partial<Record<PartState, [IconName, string]>> = {
    done: ['check', 'text-sign'],
    kept: ['lock', 'text-sign'],
    failed: ['stop', 'text-stop'],
    stopped: ['blocked', 'text-muted'],
};

/** The agents' face: whoever makes them, or a terminal for the project's own command. */
export function Face({ agent, className = 'size-5' }: { agent: string; className?: string }) {
    return agentLogos[agent] ? (
        <Logo service={agentLogos[agent]} name={agentName(agent)} bare size={className} />
    ) : (
        <Icon name="terminal" className={className} />
    );
}

/** Who has which part of the task, how they stand, and how it becomes one change. */
export function Picture({
    drawn,
    parts,
    agent,
    own,
    person,
    checked = true,
    led = true,
    tests = null,
    selected,
    onSelect,
}: {
    drawn: Drawn;
    parts: (PlannedPart & Partial<TeamPart>)[];
    agent: string;
    /** Whether the agents run on a person's own computer. */
    own: boolean;
    person: { name: string; note: string };
    checked?: boolean;
    /** Whether an agent plans first. */
    led?: boolean;
    /** What the checks said of the tests alone, once somebody tried them. */
    tests?: TestsAlone['state'] | null;
    selected: number | null;
    onSelect: (part: number) => void;
}) {
    const steps = stepsOf(parts);
    const walled = parts.some((part) => part.tests);
    const planWay = drawn.plan === 'done' ? 'passed' : 'idle';
    return (
        <div className="relative overflow-x-auto px-4 pt-3 pb-5 sm:px-5 @3xl:pt-9">
            <ol className={`flex min-w-0 flex-col @3xl:flex-row ${led ? '' : '@3xl:-mt-14'}`}>
                {led && (
                    <>
                        <Station
                            mark={drawn.lead}
                            icon={<Face agent={agent} />}
                            name="Lead"
                            note={
                                drawn.lead === 'now'
                                    ? 'Planning'
                                    : drawn.plan === 'idle'
                                      ? 'Plans the parts'
                                      : 'Planned the parts'
                            }
                        />
                        <Ways ways={[into(drawn.plan)]} />
                        <Joint mark={drawn.plan} icon="rules" says="The plan" />
                    </>
                )}
                {steps.length === 0 && (
                    <>
                        <Ways ways={['idle']} />
                        <li className="flex min-h-24 flex-1 items-center justify-center rounded-xl border border-dashed border-rule p-4 text-center text-sm text-muted @3xl:min-h-32">
                            The agents come here once there is a plan
                        </li>
                        <Ways ways={['idle']} />
                    </>
                )}
                {steps.map((places, step) => (
                    <StepOf
                        key={step}
                        number={steps.length > 1 && led ? step + 1 : null}
                        together={places.length > 1}
                        before={
                            (led || step > 0) && (
                                <Ways
                                    ways={places.map((place) => {
                                        const way = wayInto[drawn.parts[place]];
                                        return way === 'idle' && step === 0 ? planWay : way;
                                    })}
                                />
                            )
                        }
                        after={
                            <>
                                <Ways
                                    joining
                                    ways={places.map((place) => (isDone(drawn.parts[place]) ? 'passed' : 'idle'))}
                                />
                                {step < steps.length - 1 &&
                                    (walled && step === 0 ? (
                                        <Wall mark={drawn.joins[step]} tests={tests} />
                                    ) : (
                                        <Joint
                                            mark={drawn.joins[step]}
                                            icon="merged"
                                            says={`What step ${step + 1} made, put together`}
                                        />
                                    ))}
                            </>
                        }
                    >
                        {places.map((place) => (
                            <Lane
                                key={place}
                                part={parts[place]}
                                state={drawn.parts[place]}
                                agent={agent}
                                own={own}
                                afterTests={walled && step === 1}
                                selected={selected === place}
                                onSelect={() => onSelect(place)}
                            />
                        ))}
                    </StepOf>
                ))}
                <Station
                    mark={drawn.joins.at(-1) ?? 'idle'}
                    icon={<Icon name="merged" className="size-5" />}
                    name="One change"
                    note="Held to your rules"
                />
                {checked && (
                    <>
                        <Ways ways={[after(drawn.joins.at(-1) ?? 'idle')]} />
                        <Station
                            mark={drawn.checks}
                            icon={<Icon name="check" className="size-5" />}
                            name="Checks"
                            note="On all of it"
                        />
                    </>
                )}
                <Ways ways={[after(drawn.checks)]} />
                <Station
                    mark={drawn.person}
                    icon={<Icon name="people" className="size-5" />}
                    name={person.name}
                    note={person.note}
                />
            </ol>
        </div>
    );
}

function StepOf({
    number,
    together,
    before,
    after,
    children,
}: {
    /** The step's place, where there is more than one. */
    number: number | null;
    together: boolean;
    before: ReactNode;
    after: ReactNode;
    children: ReactNode;
}) {
    const says = [number && `Step ${number}`, together && 'at the same time'].filter(Boolean).join(', ');
    return (
        <>
            {before}
            <li className="relative min-w-0 @3xl:min-w-40 @3xl:flex-1">
                {says && (
                    <p className="my-1 text-xs text-muted @3xl:absolute @3xl:inset-x-0 @3xl:-top-5 @3xl:my-0 @3xl:text-center">
                        {says.charAt(0).toUpperCase() + says.slice(1)}
                    </p>
                )}
                <ul className="grid h-full auto-rows-fr">{children}</ul>
            </li>
            {after}
        </>
    );
}

function Lane({
    part,
    state,
    agent,
    own,
    afterTests,
    selected,
    onSelect,
}: {
    part: PlannedPart & Partial<TeamPart>;
    state: PartState;
    agent: string;
    own: boolean;
    afterTests: boolean;
    selected: boolean;
    onSelect: () => void;
}) {
    const mark = stateIcons[state];
    const rest = part.paths.length - 1;
    return (
        <li className="flex min-w-0 items-center py-1">
            <button
                type="button"
                onClick={onSelect}
                aria-pressed={selected}
                className={`flex w-full min-w-0 items-start gap-2.5 rounded-xl border-2 p-2.5 text-left transition-colors duration-500 hover:border-sign ${lanes[state]} ${selected ? 'ring-4 ring-live/30' : ''}`}
            >
                <span
                    className={`flex size-8 shrink-0 items-center justify-center rounded-lg border border-rule bg-white ${faces[state]}`}
                    title={agentName(agent)}
                >
                    <Face agent={agent} />
                </span>
                <span className="min-w-0 flex-1">
                    <span className="line-clamp-3 text-sm leading-snug font-medium break-words">
                        {part.title || 'A new part'}
                    </span>
                    {part.tests ? (
                        <span className="mt-0.5 block truncate text-xs text-muted" title={part.paths.join('\n')}>
                            Writes only tests
                        </span>
                    ) : (
                        <span
                            className="mt-0.5 block truncate font-mono text-xs text-muted"
                            title={part.paths.join('\n')}
                        >
                            {part.paths[0] === '**' && afterTests
                                ? 'all but the tests'
                                : (part.paths[0] ?? 'no files yet')}
                            {rest > 0 && ` +${rest}`}
                        </span>
                    )}
                    <span
                        className={`mt-1 flex items-center gap-1 text-xs ${state === 'failed' ? 'font-medium text-stop' : state === 'working' ? 'font-medium text-live-deep' : 'text-muted'}`}
                    >
                        {mark && <Icon name={mark[0]} className={`size-3.5 ${mark[1]}`} />}
                        {state === 'working' && (
                            <span className="size-2 shrink-0 rounded-full bg-live motion-safe:animate-pulse" />
                        )}
                        {partSays(part, state, own, afterTests)}
                    </span>
                </span>
            </button>
        </li>
    );
}
