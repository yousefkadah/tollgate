import { useEffect, useState } from 'react';

import { Icon } from '../icons';
import { WishRoad } from './WishRoad';
import { lasts, markOf, story, wish } from './story';

/** A made-up wish to play through, with the presses a person has to make. */
export function Example() {
    const [fails, setFails] = useState(false);
    const [step, setStep] = useState(0);
    const moments = story(fails);
    const moment = moments[Math.min(step, moments.length - 1)];
    const { press } = moment;
    useEffect(() => {
        if (press !== undefined) return;
        const timer = setTimeout(() => setStep(step + 1), lasts(moment));
        return () => clearTimeout(timer);
    }, [step, press]);
    const again = step === moments.length - 1;
    return (
        <figure className="overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
            <figcaption className="border-b border-rule px-4 py-3 sm:px-5">
                <h2 className="font-semibold">Try it with an example</h2>
                <p className="mt-0.5 text-sm text-muted">“{wish}”</p>
            </figcaption>
            {/* Played again, the trucks start anew and don't drive back. */}
            <div className="px-2 pt-2 sm:px-4">
                <WishRoad key={step === 0 ? 'start' : 'on'} scene={moment.scene} markOf={markOf} />
            </div>
            <div className="flex min-h-28 flex-wrap items-center gap-x-5 gap-y-3 border-t border-rule px-4 py-3 sm:min-h-20 sm:px-5">
                <p aria-live="polite" className="min-w-0 flex-1 basis-64 text-sm">
                    {moment.says}
                </p>
                {press !== undefined && (
                    <button
                        type="button"
                        onClick={() => setStep(again ? 0 : step + 1)}
                        className="flex min-h-10 items-center gap-2 rounded-lg border border-sign px-4 text-sm font-medium text-sign hover:bg-sign hover:text-white"
                    >
                        <Icon name={again || press === 'Try it again' ? 'retry' : step === 0 ? 'runs' : 'check'} />
                        {press}
                    </button>
                )}
                <label className="flex min-h-10 cursor-pointer items-center gap-2 text-sm">
                    <input
                        type="checkbox"
                        checked={fails}
                        onChange={(event) => {
                            setFails(event.target.checked);
                            setStep(0);
                        }}
                    />
                    What if a check fails?
                </label>
            </div>
        </figure>
    );
}
