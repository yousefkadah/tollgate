import { useEffect, useState } from 'react';

import { Icon } from '../icons';
import { LoopScene, type LoopWay, type Place, places, short } from '../map/LoopScene';
import { MapButton } from '../map/RunMap';
import { Floor, Held, Note, type PathState, Pin, type Tone, useStill } from '../map/drawing';
import { type Simulated, type What, choices, simulate } from './simulation';

/** How long each moment shows before the next. */
const STEP_MS = 3000;

const pinUp: Record<Place, number> = { project: 66, model: 66, agent: 126, gate: 156, checks: 100, you: 122, host: 66 };
const noteAt: Partial<Record<Place, [number, number]>> = { gate: [664, -24], checks: [838, 46] };

const looks: Record<Tone, string> = {
    you: 'bg-amber/15 ring-amber/50',
    bad: 'bg-stop/10 ring-stop/30',
    now: 'bg-tint ring-sign/20',
    done: 'bg-good/15 ring-good/50',
};

/** Shows what this project's rules would do with a change, before any agent makes one. */
export function Simulator({ name, project }: { name: string; project: Simulated }) {
    const still = useStill();
    const [what, setWhat] = useState<What>('works');
    const [step, setStep] = useState(0);
    const [paused, setPaused] = useState(false);
    const scenes = simulate(what, project);
    const scene = scenes[Math.min(step, scenes.length - 1)];
    const last = step >= scenes.length - 1;
    useEffect(() => {
        if (paused || last) return;
        const timer = setTimeout(() => setStep(step + 1), STEP_MS);
        return () => clearTimeout(timer);
    }, [paused, last, step, what]);

    const play = (what: What) => {
        setWhat(what);
        setStep(0);
        setPaused(false);
    };
    const paths: Partial<Record<LoopWay, PathState>> = {};
    for (const { way } of scenes.slice(0, step)) if (way) paths[way] = 'passed';
    if (scene.way) {
        paths[scene.way] =
            scene.at === 'gate' && scene.tone === 'bad' ? 'bad' : scene.moving.length === 0 ? 'passed' : 'on';
    }
    return (
        <div className="overflow-hidden rounded-xl border border-rule">
            <div className="p-3 sm:p-4">
                <p className="mb-2 text-sm font-medium">What if an agent does this?</p>
                <div className="flex flex-wrap gap-2" role="group" aria-label="What the agent does">
                    {choices(project).map((choice) => (
                        <button
                            key={choice.what}
                            type="button"
                            aria-pressed={choice.what === what}
                            onClick={() => play(choice.what)}
                            className={`min-h-10 rounded-lg border px-3 text-left text-sm break-all ${
                                choice.what === what
                                    ? 'border-sign bg-tint font-medium text-sign'
                                    : 'border-rule bg-white hover:bg-paper'
                            }`}
                        >
                            {choice.label}
                        </button>
                    ))}
                </div>
            </div>
            <Floor label={`${scene.title}. ${scene.text}`} focus={places[scene.at]} paused={paused}>
                <LoopScene
                    names={{ project: short(name), agent: 'An agent', person: 'You', host: project.hostName }}
                    room="Sandbox"
                    hostSign={project.host === 'local' ? 'folder' : 'request'}
                    checked
                    delivers
                    lit={{ [scene.at]: scene.tone }}
                    paths={paths}
                    moving={scene.moving}
                    agent={scene.at === 'agent' ? 'work' : 'rest'}
                    waitedFor={scene.at === 'you'}
                    gate={scene.gate}
                    checks={scene.checks}
                    centre={null}
                >
                    {scene.gate === 'bad' && <Held at={[-6, -1.6]} kind="change" />}
                    <Pin at={places[scene.at]} up={pinUp[scene.at]} tone={scene.tone} />
                    {scene.note && noteAt[scene.at] && (
                        <Note x={noteAt[scene.at]![0]} y={noteAt[scene.at]![1]} {...scene.note} />
                    )}
                </LoopScene>
            </Floor>
            <div className="space-y-3 p-3 sm:p-4">
                <div className={`rounded-lg p-3 ring-1 ${looks[scene.tone]}`} role="status">
                    <p className="font-medium">{scene.title}</p>
                    <p className="mt-0.5 text-sm break-words">{scene.text}</p>
                </div>
                <div className="flex flex-wrap items-center gap-3">
                    <ol className="flex flex-1 gap-1.5" aria-label="Moments">
                        {scenes.map(({ title }, index) => (
                            <li key={title} className="max-w-16 flex-1">
                                <button
                                    type="button"
                                    onClick={() => {
                                        setPaused(true);
                                        setStep(index);
                                    }}
                                    aria-label={title}
                                    aria-current={index === step ? 'step' : undefined}
                                    className="flex h-8 w-full items-center"
                                >
                                    <span
                                        className={`h-1.5 w-full rounded-full ${index > step ? 'bg-rule' : index === step && scene.tone === 'bad' ? 'bg-stop' : 'bg-sign'}`}
                                    />
                                </button>
                            </li>
                        ))}
                    </ol>
                    {last || paused ? (
                        <MapButton icon="retry" onClick={() => play(what)}>
                            Play again
                        </MapButton>
                    ) : (
                        !still && (
                            <MapButton pressed={paused} onClick={() => setPaused(true)}>
                                Pause
                            </MapButton>
                        )
                    )}
                </div>
                <p className="flex items-start gap-1.5 text-xs text-muted">
                    <Icon name="helper" className="mt-0.5 size-3.5 shrink-0" />
                    Made from the rules on this page. No agent runs and nothing changes.
                </p>
            </div>
        </div>
    );
}
