import { Link } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { Icon } from '../icons';
import { MapButton } from '../map/RunMap';
import { CrewRoad, useTruck } from '../task/CrewRoad';
import { Messages } from '../task/Messages';
import { OtherCard, Rows } from '../task/Others';
import { type StoryKey, looksAt, players, saidBy, standsIn, stories, task } from '../task/example';

/** How long each step stays while it plays. */
const STEP_MS = 3200;

const keys = Object.keys(stories) as StoryKey[];

/** How several agents share a task, played on a made-up one. `start` leads to starting a real one. */
export function Together({ start }: { start: string | null }) {
    const [story, setStory] = useState<StoryKey>('well');
    const [step, setStep] = useState(0);
    const [playing, setPlaying] = useState(false);
    const [who, setWho] = useState<string | null>(null);
    const { beats } = stories[story];
    const last = step === beats.length - 1;
    const truck = useTruck({ story, stands: standsIn(story), index: step, on: true, rests: () => {} });
    useEffect(() => {
        if (!playing) return;
        const timer = setTimeout(() => (last ? setPlaying(false) : setStep(step + 1)), last ? 0 : STEP_MS);
        return () => clearTimeout(timer);
    }, [playing, step, last]);

    const play = (key: StoryKey, from: number) => {
        setStory(key);
        setStep(from);
        setPlaying(true);
    };
    const open = players.find(({ key }) => key === who);
    return (
        <section aria-labelledby="together" className="mt-10">
            <div className="mb-4">
                <h2 id="together" className="text-2xl font-semibold text-balance">
                    How agents work together
                </h2>
                <p className="mt-1 text-sm text-muted">A made-up task: “{task}”</p>
            </div>
            <div className="@container overflow-hidden rounded-2xl border border-rule bg-white shadow-sm">
                <CrewRoad
                    figures={players}
                    looks={looksAt(story, step)}
                    truck={truck}
                    picked={who}
                    onPick={(key) => {
                        setWho(who === key ? null : key);
                        setPlaying(false);
                    }}
                    label="Everyone who works on the task, from the planner to you"
                />
                <div className="p-4 sm:p-6">
                    <div className="flex flex-wrap items-center justify-between gap-3">
                        <div className="flex gap-2">
                            {playing ? (
                                <MapButton icon="pause" onClick={() => setPlaying(false)}>
                                    Pause
                                </MapButton>
                            ) : (
                                <MapButton icon={last ? 'retry' : 'play'} onClick={() => play(story, last ? 0 : step)}>
                                    {last ? 'Play again' : 'Play'}
                                </MapButton>
                            )}
                            {!last && (
                                <MapButton
                                    onClick={() => {
                                        setPlaying(false);
                                        setStep(step + 1);
                                    }}
                                >
                                    Next
                                </MapButton>
                            )}
                        </div>
                        <div role="group" aria-label="What happens" className="flex flex-wrap gap-2">
                            {keys.map((key) => (
                                <button
                                    key={key}
                                    type="button"
                                    aria-pressed={key === story}
                                    onClick={() => play(key, 0)}
                                    className={`flex h-9 items-center rounded-full border px-3 text-sm ${
                                        key === story
                                            ? 'border-sign bg-sign text-white'
                                            : 'border-rule bg-white hover:border-sign hover:text-sign'
                                    }`}
                                >
                                    {stories[key].name}
                                </button>
                            ))}
                        </div>
                    </div>
                    <p role="status" className="mt-5 text-xl font-semibold text-balance">
                        {beats[step].now}
                    </p>
                    {open && (
                        <div className="mt-4 rounded-xl border border-sign">
                            <OtherCard figure={open} onClose={() => setWho(null)}>
                                <Rows
                                    rows={[
                                        ['Gets', open.gets],
                                        ['Gives', open.gives],
                                        ['Keep in mind', open.never],
                                    ]}
                                />
                            </OtherCard>
                        </div>
                    )}
                    <div className="mt-3 min-h-40">
                        <Messages messages={saidBy(story, step)} figures={players} />
                    </div>
                    {start && (
                        <p className="flex flex-wrap items-center gap-x-3 border-t border-rule pt-4 text-sm">
                            For a task of your own, choose “A team” when you start a run.
                            <Link
                                href={start}
                                className="inline-flex min-h-9 items-center gap-1 font-medium text-sign hover:underline"
                            >
                                Start a run
                                <Icon name="arrow" className="size-4" />
                            </Link>
                        </p>
                    )}
                </div>
            </div>
        </section>
    );
}
