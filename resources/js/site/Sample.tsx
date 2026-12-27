import { type ReactNode, useEffect, useRef, useState } from 'react';

import { Icon } from '../components/icons';
import { useWindow } from '../components/road/RoadBox';
import { TaskRoad } from '../components/task/TaskRoad';
import { Who } from '../components/task/Who';
import { type Member, type State, cardOf, everyone } from '../components/task/cast';
import { useInSight, usePlay } from '../components/task/play';
import { Face } from '../components/teams/Face';
import { cast, says, stories, tale, task } from './task';

const stands: Record<State, string> = {
    ahead: 'text-muted',
    waiting: 'text-muted',
    working: 'text-live-deep',
    done: 'text-sign',
    kept: 'text-sign',
    failed: 'text-stop',
    stopped: 'text-muted',
    nothing: 'text-muted',
};

/** One made-up task on Tollgate's own road, for somebody who reads the website. */
export function Sample() {
    const [big, setBig] = useState(false);
    const road = useRef<HTMLDivElement>(null);
    const card = useRef<HTMLDivElement>(null);
    const begun = useRef(false);
    useWindow(big, () => setBig(false));

    const shown = usePlay({ told: task, cast, tale, stories, tell: says, from: tale.moments[0].key });
    const { story, moments, index, last, words, playing, paused, member } = shown;
    const goes = playing && !paused;
    useInSight(card, big ? null : (member?.key ?? null));

    // It starts by itself once, when it comes into view, unless someone wants less motion or was faster.
    useEffect(() => {
        if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
        const sight = new IntersectionObserver(
            ([entry]) => {
                if (!entry.isIntersecting) return;
                sight.disconnect();
                if (!begun.current) shown.play(null);
            },
            { threshold: 0.6 },
        );
        sight.observe(road.current!);
        return () => sight.disconnect();
    }, []);
    const begin = () => {
        begun.current = true;
    };

    const inside = 'mx-auto w-[min(1120px,100%-40px)]';
    return (
        <div
            onPointerDownCapture={begin}
            onKeyDownCapture={begin}
            className={`@container text-ink ${big ? 'fixed inset-0 z-50 flex flex-col bg-paper' : ''}`}
        >
            <div
                className={`${inside} flex flex-col gap-x-3 gap-y-2 @3xl:flex-row @3xl:items-center ${big ? 'py-3' : 'pb-4'}`}
            >
                <h3 id="what-if" className="font-semibold">
                    What if
                </h3>
                <ul
                    aria-labelledby="what-if"
                    className="-mx-5 flex shrink-0 gap-2 overflow-x-auto px-5 pb-1 @3xl:mx-0 @3xl:shrink @3xl:flex-wrap @3xl:overflow-visible @3xl:px-0 @3xl:pb-0"
                >
                    <Choice on={story === null} onClick={() => shown.play(null)}>
                        All goes well
                    </Choice>
                    {stories.map(({ key, ask }) => (
                        <Choice key={key} on={story?.key === key} onClick={() => shown.play(key)}>
                            {ask}
                        </Choice>
                    ))}
                </ul>
            </div>
            <div ref={road} className={big ? 'flex min-h-0 flex-1 flex-col' : ''}>
                <TaskRoad
                    world={{
                        track: shown.track,
                        cast: shown.cast,
                        name: 'shop',
                        agent: task.run.agent,
                        color: '#3f57d9',
                        host: 'github',
                        own: false,
                        gate: 'Your gate',
                    }}
                    doing={shown.doing}
                    showing={shown.showing}
                    picked={member?.key ?? null}
                    onPick={shown.press}
                    onRest={shown.rests}
                    label={`The task’s road. ${words.title}. ${words.text}`}
                    note={null}
                    big={big}
                    onBig={setBig}
                    instead={
                        <img
                            src="task-road.jpg"
                            alt="A picture of the task’s road"
                            className="h-80 w-full object-cover object-right @3xl:h-[26rem]"
                        />
                    }
                />
            </div>
            <div className={`${inside} gap-x-14 gap-y-8 ${big ? 'py-4' : 'grid pt-6 @3xl:grid-cols-2'}`}>
                {/* There is no room for both on a phone that shows nothing but the road. */}
                <div className={big && member ? 'hidden @3xl:block' : ''}>
                    <div className="flex items-center gap-2">
                        <Step says="The moment before" back go={index > 0 ? () => shown.go(index - 1) : null} />
                        <button
                            type="button"
                            onClick={() =>
                                goes
                                    ? shown.hold(true)
                                    : index === last
                                      ? shown.play(story?.key ?? null)
                                      : shown.hold(false)
                            }
                            className="min-h-11 w-36 rounded-[10px] bg-sign px-4 font-extrabold text-white hover:bg-sign-deep"
                        >
                            {goes ? 'Pause' : index === last ? 'Play again' : 'Play'}
                        </button>
                        <Step says="The next moment" go={index < last ? () => shown.go(index + 1) : null} />
                        <p className="ml-3 text-muted">
                            {index + 1} of {moments.length}
                        </p>
                    </div>
                    <div
                        aria-live="polite"
                        className={`${big ? 'mt-4 @3xl:min-h-24' : 'mt-6 @3xl:min-h-0'} min-h-52 @lg:min-h-40`}
                    >
                        <h3 className="text-2xl leading-tight font-extrabold tracking-tight">{words.title}</h3>
                        <p className="mt-2 max-w-prose text-lg leading-relaxed">{words.text}</p>
                    </div>
                </div>
                {member && (
                    <div
                        ref={card}
                        className={`bg-white ${
                            big
                                ? // With room beside the road's middle it lies over it, below the buttons there.
                                  '-mx-5 -my-4 max-h-[45vh] overflow-y-auto @3xl:absolute @3xl:top-36 @3xl:right-3 @3xl:z-30 @3xl:m-0 @3xl:max-h-[calc(100%-10rem)] @3xl:w-104 @3xl:rounded-2xl @3xl:shadow-lg'
                                : 'order-first -mx-4 rounded-2xl sm:-mx-5 @3xl:order-none'
                        }`}
                    >
                        <Who
                            member={member}
                            state={shown.doing.states[member.key] ?? member.state}
                            told={task}
                            cast={shown.cast}
                            over={shown.over}
                            onClose={shown.close}
                        />
                    </div>
                )}
                {!member && !big && <Crew states={shown.doing.states} onPick={shown.press} />}
            </div>
        </div>
    );
}

function Choice({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }) {
    return (
        <li className="shrink-0">
            <button
                type="button"
                aria-pressed={on}
                onClick={onClick}
                className={`min-h-11 rounded-[10px] border-2 px-4 font-semibold whitespace-nowrap ${
                    on ? 'border-sign bg-sign text-white' : 'border-[#97a5d4] bg-white hover:border-sign'
                }`}
            >
                {children}
            </button>
        </li>
    );
}

function Step({ says: label, back = false, go }: { says: string; back?: boolean; go: (() => void) | null }) {
    return (
        <button
            type="button"
            disabled={go === null}
            onClick={() => go?.()}
            aria-label={label}
            title={label}
            className="flex size-11 items-center justify-center rounded-[10px] border-2 border-sign bg-white text-sign hover:bg-paper disabled:border-rule disabled:text-muted/50"
        >
            <Icon name="arrow" className={`size-5 ${back ? 'rotate-180' : ''}`} />
        </button>
    );
}

/** Everyone who works on the task, and how they stand at this moment. */
function Crew({ states, onPick }: { states: Record<string, State>; onPick: (key: string) => void }) {
    return (
        <ul>
            {everyone(cast).map((member) => (
                <li key={member.key} className="border-t border-rule first:border-t-0">
                    <button
                        type="button"
                        onClick={() => onPick(member.key)}
                        className="group flex w-full items-center gap-3 py-2 text-left"
                    >
                        <Face agent={member.agent} className="size-6 shrink-0" />
                        <span className="min-w-0 flex-1">
                            <span className="block leading-snug font-semibold group-hover:text-sign">
                                {member.name}
                            </span>
                            <span className="block text-base leading-snug text-muted">{doesOf(member)}</span>
                        </span>
                        <span className={`text-base ${stands[states[member.key]]}`}>{standsAs(member, states)}</span>
                    </button>
                </li>
            ))}
        </ul>
    );
}

const doesOf = (member: Member) => cardOf(member, task, cast).does;
const standsAs = (member: Member, states: Record<string, State>) =>
    cardOf({ ...member, state: states[member.key], took: null }, task, cast).says;
