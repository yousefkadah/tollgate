import { useState } from 'react';

import type { ChangeGuide, GuideEffect, GuidePlace, GuideStep, ShownGuide } from '../../types';
import CommandBox from '../CommandBox';
import { Icon } from '../icons';
import { Logo, agentLogos } from '../logos';
import { agentLabels } from '../rules/summary';
import { Text } from './Text';

/** Takes the reader to a place in the change, if it is in it. */
export type GoTo = (place: GuidePlace) => (() => void) | null;

const effects: Record<GuideEffect, { label: string; at: string; look: string }> = {
    faster: { label: 'Faster', at: '12.5%', look: 'bg-good text-ink' },
    same: { label: 'About the same', at: '50%', look: 'bg-tint text-ink' },
    slower: { label: 'Slower', at: '87.5%', look: 'bg-amber text-ink' },
    unknown: { label: 'Can’t tell from the code', at: '50%', look: 'bg-paper text-muted' },
};

const flows = [
    { key: 'simple', label: 'Simple flow' },
    { key: 'speed', label: 'Performance flow' },
] as const;

/** What an agent says the change does, above the lines themselves. It explains; it decides nothing. */
export default function Guide({ shown, goTo }: { shown: ShownGuide; goTo: GoTo }) {
    const [flow, setFlow] = useState<(typeof flows)[number]['key']>('simple');
    const { guide, by, why_not: whyNot, command } = shown;
    if (!guide) return <NoGuide whyNot={whyNot} command={command} />;
    return (
        <section aria-labelledby="guide-title" className="mb-4 rounded-xl border border-rule bg-white shadow-sm">
            <div className="p-4 sm:p-5">
                <div className="flex flex-wrap items-center gap-2 text-sm text-muted">
                    {by && agentLogos[by] && <Logo service={agentLogos[by]} name={by} bare size="size-4" />}
                    <h3 id="guide-title">Explained by {by ? (agentLabels[by] ?? by) : 'an agent'}</h3>
                </div>
                <p className="mt-2 max-w-3xl text-lg leading-7 font-medium">
                    <Text text={guide.summary} />
                </p>
                <div
                    role="tablist"
                    aria-label="Ways to see the change"
                    className="mt-4 inline-flex gap-1 rounded-lg bg-paper p-1 ring-1 ring-rule"
                >
                    {flows.map(({ key, label }) => (
                        <button
                            key={key}
                            type="button"
                            role="tab"
                            id={`flow-${key}`}
                            aria-controls="flow"
                            aria-selected={flow === key}
                            onClick={() => setFlow(key)}
                            className={`min-h-9 rounded-md px-3 text-sm ${flow === key ? 'bg-white font-medium shadow-sm ring-1 ring-rule' : 'text-muted hover:text-ink'}`}
                        >
                            {label}
                        </button>
                    ))}
                </div>
                <div id="flow" role="tabpanel" aria-labelledby={`flow-${flow}`} className="mt-4">
                    {flow === 'simple' ? (
                        <SimpleFlow guide={guide} goTo={goTo} />
                    ) : (
                        <SpeedFlow speed={guide.speed} goTo={goTo} />
                    )}
                </div>
            </div>
            <p className="rounded-b-xl border-t border-rule bg-paper px-4 py-2 text-xs text-muted sm:px-5">
                An agent wrote this and can be wrong. It counts for nothing in the approval, so read the lines too.
            </p>
        </section>
    );
}

function NoGuide({ whyNot, command }: { whyNot: string | null; command: string | null }) {
    if (!command) {
        return (
            <p className="mb-4 rounded-xl border border-rule bg-white px-4 py-3 text-sm text-muted">
                No guide to this change: {whyNot}.
            </p>
        );
    }
    return (
        <section aria-labelledby="guide-title" className="mb-4 rounded-xl border border-rule bg-white p-4 shadow-sm">
            <h3 id="guide-title" className="flex items-center gap-2 font-medium">
                <Logo service="claude" name="Claude Code" bare size="size-5" />
                Have Claude explain this change
            </h3>
            <p className="mt-1 mb-3 text-sm text-muted">
                {whyNot && <>The last try gave no guide: {whyNot}. </>}
                Run this in your terminal to see what happens before and now, and what it does to speed. Claude can only
                read the change, and it uses a little of your plan.
            </p>
            <CommandBox command={command} />
        </section>
    );
}

function SimpleFlow({ guide, goTo }: { guide: ChangeGuide; goTo: GoTo }) {
    return (
        <div className={guide.before.length > 0 ? 'grid gap-4 md:grid-cols-2' : ''}>
            {guide.before.length > 0 && <Steps title="Before" steps={guide.before} goTo={goTo} />}
            <Steps title={guide.before.length > 0 ? 'Now' : 'What happens now'} steps={guide.after} goTo={goTo} now />
        </div>
    );
}

function Steps({ title, steps, goTo, now }: { title: string; steps: GuideStep[]; goTo: GoTo; now?: boolean }) {
    return (
        <div className={`rounded-xl p-4 ${now ? 'bg-tint/60' : 'bg-paper'}`}>
            <h4 className="mb-3 text-sm font-semibold">{title}</h4>
            {steps.length === 0 && <p className="text-sm text-muted">Nothing. It was taken out.</p>}
            <ol>
                {steps.map((step, index) => (
                    <li key={index} className="relative flex gap-3 pb-4 last:pb-0">
                        {index < steps.length - 1 && (
                            <span className="absolute top-7 bottom-0 left-[13px] w-0.5 bg-rule" aria-hidden="true" />
                        )}
                        <span
                            className={`z-10 flex size-7 shrink-0 items-center justify-center rounded-full text-xs font-semibold tabular-nums ${step.changed ? 'bg-sign text-white' : 'border border-rule bg-white text-muted'}`}
                        >
                            {index + 1}
                        </span>
                        <div
                            className={`min-w-0 flex-1 rounded-lg border bg-white px-3 py-2 text-sm ${step.changed ? 'border-sign' : 'border-rule'}`}
                        >
                            {step.changed && (
                                <span className="float-right ml-2 rounded-full bg-sign px-2 py-0.5 text-xs font-medium text-white">
                                    Changed
                                </span>
                            )}
                            <Text text={step.text} />
                            <PlaceLink place={step.place} goTo={goTo} />
                        </div>
                    </li>
                ))}
            </ol>
        </div>
    );
}

function SpeedFlow({ speed, goTo }: { speed: ChangeGuide['speed']; goTo: GoTo }) {
    const effect = effects[speed.effect];
    return (
        <div className="space-y-4">
            <div className="grid items-center gap-4 rounded-xl bg-paper p-4 sm:grid-cols-[14rem_1fr]">
                <div>
                    <p className="font-semibold">{effect.label}</p>
                    {speed.effect !== 'unknown' && (
                        <div className="mt-2" aria-hidden="true">
                            <div className="relative grid h-2.5 grid-cols-[1fr_2fr_1fr] gap-0.5">
                                <span className="rounded-l-full bg-good" />
                                <span className="bg-rule" />
                                <span className="rounded-r-full bg-amber" />
                                <span
                                    className="absolute top-1/2 size-5 -translate-1/2 rounded-full border-4 border-white bg-sign shadow"
                                    style={{ left: effect.at }}
                                />
                            </div>
                            <div className="mt-1.5 flex justify-between text-xs text-muted">
                                <span>Faster</span>
                                <span>Slower</span>
                            </div>
                        </div>
                    )}
                </div>
                <p className="text-sm">
                    <Text text={speed.summary} />
                </p>
            </div>
            {speed.parts.map((part, index) => (
                <div key={index} className="rounded-xl border border-rule p-3 text-sm sm:p-4">
                    <div className="flex flex-wrap items-center gap-2">
                        <h4 className="min-w-0 flex-1 basis-40 font-medium">
                            <Text text={part.text} />
                        </h4>
                        <span className={`rounded-full px-2 py-0.5 text-xs font-medium ${effects[part.effect].look}`}>
                            {effects[part.effect].label}
                        </span>
                    </div>
                    <div className="mt-2 grid items-center gap-2 sm:grid-cols-[1fr_auto_1fr]">
                        <Work title="Before" text={part.before} />
                        <Icon name="arrow" className="mx-auto size-4 rotate-90 text-muted sm:rotate-0" />
                        <Work title="Now" text={part.after} now />
                    </div>
                    <PlaceLink place={part.place} goTo={goTo} />
                </div>
            ))}
        </div>
    );
}

function Work({ title, text, now }: { title: string; text: string; now?: boolean }) {
    return (
        <div className={`rounded-lg px-3 py-2 ${now ? 'bg-tint/60' : 'bg-paper'}`}>
            <p className="text-xs text-muted">{title}</p>
            <p>
                <Text text={text} />
            </p>
        </div>
    );
}

function PlaceLink({ place, goTo }: { place: GuidePlace | null; goTo: GoTo }) {
    if (!place) return null;
    const go = goTo(place);
    const text = `${place.path.slice(place.path.lastIndexOf('/') + 1)}${place.line ? `, line ${place.line}` : ''}`;
    return go ? (
        <button
            type="button"
            onClick={go}
            title={place.path}
            className="mt-1 block text-left text-xs text-sign hover:underline"
        >
            <Text text={text} />
        </button>
    ) : (
        <p title={place.path} className="mt-1 text-xs text-muted">
            <Text text={text} />
        </p>
    );
}
