import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { agentShort } from '../agents';
import { Icon } from '../icons';
import { ago } from '../progress';
import { OWN_COMPUTER } from '../rules/summary';
import { LoopScene, type Place, hostNames, places, short } from './LoopScene';
import { MapButton } from './RunMap';
import { Chip, Floor, Label, type Tone } from './drawing';
import { type PlacedRun, type SystemMapData, type WaitingRef, doing } from './system';

const placeOf: Record<PlacedRun['at'], Place> = {
    sealed: 'agent',
    agent: 'agent',
    scope: 'gate',
    verified: 'checks',
    reviewers: 'checks',
    approved: 'you',
    delivered: 'host',
    merged: 'host',
    finished: 'you',
    audit: 'host',
};

/** How far over a place the lowest of its runs' names hangs. */
const nameUp: Record<Place, number> = {
    project: 82,
    model: 82,
    agent: 158,
    gate: 166,
    checks: 142,
    you: 148,
    host: 82,
};

/** How many names fit over one place. */
const STACK = 2;

/** Every run in the loop now, pinned where it is. Merged changes have left the loop. */
export function AgentsMap({ map, waiting }: { map: SystemMapData; waiting: WaitingRef[] }) {
    const runs = map.runs.filter((run) => run.at !== 'audit');
    const [picked, setPicked] = useState<number | null>(null);
    const [paused, setPaused] = useState(false);
    const yours = (run: PlacedRun) =>
        waiting.some((item) => item.id === run.id && ['change', 'plan', 'own_computer'].includes(item.kind));
    const chosen = runs.find((run) => run.id === picked) ?? runs.find(yours) ?? runs[0];
    const forYou = runs.filter(yours).length;

    const lit: Partial<Record<Place, Tone>> = {};
    for (const run of runs) lit[placeOf[run.at]] = placeOf[run.at] === 'you' ? 'you' : (lit[placeOf[run.at]] ?? 'now');
    const has = (...at: PlacedRun['at'][]) => runs.some((run) => at.includes(run.at));
    const atWork = runs.filter((run) => run.at === 'agent' && !run.unopened && run.status !== 'awaiting_plan').length;
    const only = (names: string[], several: string) => (new Set(names).size === 1 ? names[0] : several);

    return (
        <div className="grid @4xl:grid-cols-[minmax(0,1fr)_19rem]">
            <div className="min-w-0">
                <ul className="flex flex-wrap gap-2 px-4 pt-3 pb-2 sm:px-5 sm:pb-0">
                    <Chip label="Agents at work">{atWork}</Chip>
                    <Chip label="Waiting for you" tone={forYou > 0 ? 'you' : undefined}>
                        {forYou}
                    </Chip>
                    <Chip label="Open for review">{runs.filter((run) => run.at === 'merged').length}</Chip>
                </ul>
                <Floor
                    label={
                        runs.length === 0
                            ? 'No run is in your loop now.'
                            : `Runs in your loop: ${runs.map((run) => `#${run.id} ${doing(run, yours(run))}`).join(', ')}`
                    }
                    focus={chosen ? places[placeOf[chosen.at]] : [0, 0]}
                    paused={paused}
                >
                    <LoopScene
                        names={{
                            project: short(
                                only(
                                    runs.map((run) => run.project ?? 'Your project'),
                                    'Your projects',
                                ),
                            ),
                            agent: only(
                                runs.map((run) => agentShort(run.agent)),
                                'Your agents',
                            ),
                            model: runs.length > 1 ? 'Their models' : undefined,
                            person: 'You',
                            host: map.hosts.length === 1 ? hostNames[map.hosts[0]] : 'Your code hosts',
                        }}
                        room={
                            runs.length > 0 && runs.every((run) => run.agent === OWN_COMPUTER)
                                ? 'Own computer'
                                : 'Sandbox'
                        }
                        hostSign={map.hosts.every((host) => host === 'local') ? 'folder' : 'request'}
                        checked
                        delivers
                        lit={lit}
                        paths={{
                            seal: has('sealed') ? 'on' : 'idle',
                            talk: has('agent') ? 'on' : 'idle',
                            patch: has('scope') ? 'on' : 'idle',
                            through: has('verified', 'reviewers') ? 'on' : 'idle',
                            result: has('approved') ? 'you' : 'idle',
                            ship: has('delivered') ? 'on' : 'idle',
                        }}
                        moving={[
                            ...(has('sealed') ? [{ way: 'seal', kind: 'copy' } as const] : []),
                            ...(has('agent') ? [{ way: 'talk', kind: 'talk', both: true } as const] : []),
                            ...(has('scope') ? [{ way: 'patch', kind: 'change' } as const] : []),
                            ...(has('verified', 'reviewers') ? [{ way: 'through', kind: 'change' } as const] : []),
                            ...(has('approved') ? [{ way: 'result', kind: 'result' } as const] : []),
                            ...(has('delivered') ? [{ way: 'ship', kind: 'change' } as const] : []),
                        ]}
                        agent={atWork > 0 ? 'work' : 'rest'}
                        waitedFor={forYou > 0}
                        gate="idle"
                        checks={has('verified', 'reviewers') ? 'busy' : 'off'}
                        centre={{
                            title: runs.length === 1 ? '1 run' : `${runs.length} runs`,
                            note: 'in your loop now',
                            again: false,
                        }}
                    >
                        {(Object.keys(places) as Place[]).flatMap((place) => {
                            const here = runs.filter((run) => placeOf[run.at] === place);
                            // The chosen one always shows, whatever else is there.
                            here.sort((a, b) => Number(b.id === chosen?.id) - Number(a.id === chosen?.id));
                            const shown = here.slice(0, here.length > STACK ? STACK - 1 : STACK);
                            const names = shown.map((run, level) => (
                                <g key={run.id} onClick={() => setPicked(run.id)} className="cursor-pointer">
                                    <Label
                                        at={places[place]}
                                        dy={-nameUp[place] - level * 42}
                                        tone={run.id === chosen?.id ? 'now' : undefined}
                                    >
                                        {`#${run.id} ${agentShort(run.agent)}`}
                                    </Label>
                                </g>
                            ));
                            if (here.length > shown.length) {
                                names.push(
                                    <Label key={place} at={places[place]} dy={-nameUp[place] - shown.length * 42}>
                                        {`${here.length - shown.length} more`}
                                    </Label>,
                                );
                            }
                            return names;
                        })}
                    </LoopScene>
                </Floor>
                <div className="flex justify-end px-4 pt-3 pb-4 sm:px-5 sm:pt-0">
                    <MapButton pressed={paused} onClick={() => setPaused(!paused)}>
                        {paused ? 'Move' : 'Pause'}
                    </MapButton>
                </div>
            </div>
            <div className="flex flex-col border-t border-rule p-4 sm:p-5 @4xl:border-t-0 @4xl:border-l">
                <h3 className="text-xs text-muted">In your loop now</h3>
                {chosen ? (
                    <>
                        <ul className="-mx-2 mt-2 max-h-96 overflow-y-auto">
                            {runs.map((run) => (
                                <li key={run.id}>
                                    <button
                                        type="button"
                                        onClick={() => setPicked(run.id)}
                                        aria-pressed={run.id === chosen.id}
                                        className={`w-full rounded-lg px-2 py-2 text-left text-sm ${run.id === chosen.id ? 'bg-tint' : 'hover:bg-paper'}`}
                                    >
                                        <span className="flex items-baseline gap-2">
                                            <span className="font-semibold text-sign tabular-nums">#{run.id}</span>
                                            <span className="line-clamp-2 font-medium">{run.title}</span>
                                        </span>
                                        <span className="mt-0.5 flex items-center gap-1.5 text-xs text-muted">
                                            {yours(run) && (
                                                <span
                                                    className="size-2 shrink-0 rounded-full bg-amber"
                                                    aria-hidden="true"
                                                />
                                            )}
                                            {agentShort(run.agent)} · {doing(run, yours(run))} · {ago(run.since)}
                                        </span>
                                    </button>
                                </li>
                            ))}
                        </ul>
                        <Link
                            href={`/runs/${chosen.id}`}
                            className="mt-3 flex h-10 items-center justify-center gap-1.5 rounded-lg bg-sign px-3 text-sm font-medium text-white hover:bg-sign-deep"
                        >
                            Open run #{chosen.id}
                            <Icon name="arrow" className="size-4" />
                        </Link>
                    </>
                ) : (
                    <p className="mt-2 rounded-lg bg-paper px-3 py-2.5 text-sm text-muted">
                        No run is in your loop now. Start one and follow it here.
                    </p>
                )}
            </div>
        </div>
    );
}
