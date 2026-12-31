import { type CSSProperties, useState } from 'react';

import { Icon } from '../icons';
import type { Door } from './door';
import { type Driver, drive, drivers, stops } from './drive';

/** Where each stop is on the road, in the drawing's own units. */
const AT = [90, 270, 450, 630];
/** How far before its gate a car waits. */
const BEFORE = 46;
const paint: Record<Driver, string> = { new: '#0f5fa8', works_here: '#0b6e6e', left: '#9a4a00' };

/** The way in with a work account, for trying who gets how far. */
export default function WorkRoad({ door, hours }: { door: Door; hours: number }) {
    const [who, setWho] = useState<Driver>('new');
    const [given, setGiven] = useState(false);
    const now = drive(door, who, given, hours);
    const waits = now.at < 3;
    const to = AT[now.at] - (waits ? BEFORE : 0);
    const from = who === 'new' && given ? AT[2] - BEFORE : AT[0];
    return (
        <figure className="overflow-hidden rounded-2xl border border-rule bg-white shadow-sm">
            <fieldset className="flex flex-wrap items-center gap-2 border-b border-rule px-4 py-3">
                <legend className="sr-only">Who signs in</legend>
                {drivers.map(({ key, says }) => (
                    <label
                        key={key}
                        className={`cursor-pointer rounded-full border px-3.5 py-1.5 text-sm font-medium has-focus-visible:outline-3 has-focus-visible:outline-offset-2 has-focus-visible:outline-amber ${
                            who === key ? 'border-sign bg-sign text-white' : 'border-rule hover:border-sign'
                        }`}
                    >
                        <input
                            type="radio"
                            name="driver"
                            checked={who === key}
                            onChange={() => {
                                setWho(key);
                                setGiven(false);
                            }}
                            className="sr-only"
                        />
                        {says}
                    </label>
                ))}
            </fieldset>
            <div className="px-3 pt-4">
                <svg viewBox="0 0 720 120" className="block w-full" aria-hidden="true">
                    <rect x="0" y="62" width="720" height="44" fill="#091540" />
                    <path
                        d="M8 84 H712"
                        stroke="#fff"
                        strokeOpacity="0.55"
                        strokeWidth="3"
                        strokeDasharray="18 14"
                        fill="none"
                    />
                    <Screen />
                    <Gate x={AT[1]} open={now.known} />
                    <Gate x={AT[2]} open={now.role} />
                    <House lit={!waits} />
                    <g
                        key={`${who}-${given}`}
                        className="work-road-car"
                        style={
                            {
                                '--from': `${from}px`,
                                '--to': `${to}px`,
                                transform: 'translateX(var(--to))',
                            } as CSSProperties
                        }
                    >
                        <Car color={paint[who]} />
                    </g>
                </svg>
                <ol className="mt-2 grid grid-cols-4 text-center text-xs" aria-label="The way in">
                    {stops(door).map((stop, index) => (
                        <li
                            key={stop}
                            aria-current={index === now.at ? 'step' : undefined}
                            className={`px-1 ${index === now.at ? 'font-semibold text-ink' : 'text-muted'}`}
                        >
                            {stop}
                        </li>
                    ))}
                </ol>
            </div>
            <figcaption className="flex min-h-24 flex-wrap items-center gap-3 px-4 py-4 text-sm sm:min-h-0">
                <p aria-live="polite" className="min-w-0 flex-1 basis-64">
                    {now.says}
                </p>
                {who === 'new' && !given && (
                    <button
                        type="button"
                        onClick={() => setGiven(true)}
                        className="flex min-h-10 items-center gap-2 rounded-lg border border-sign px-4 font-medium text-sign hover:bg-sign hover:text-white"
                    >
                        <Icon name="people" />
                        Give them a role
                    </button>
                )}
            </figcaption>
        </figure>
    );
}

function Screen() {
    return (
        <g transform={`translate(${AT[0]} 0)`}>
            <rect x="-26" y="12" width="52" height="36" rx="5" fill="#fff" stroke="#1b2cc1" strokeWidth="3" />
            <rect x="-15" y="25" width="30" height="10" rx="3" fill="#1b2cc1" />
            <path d="M0 48 V62" stroke="#1b2cc1" strokeWidth="4" />
        </g>
    );
}

function Gate({ x, open }: { x: number; open: boolean }) {
    return (
        <g transform={`translate(${x} 0)`}>
            <rect x="-13" y="26" width="26" height="36" rx="4" fill={open ? '#1b2cc1' : '#5b6178'} />
            <circle cx="0" cy="38" r="5" fill={open ? '#7fe0a8' : '#f2b705'} />
            <g
                className="map-arm"
                style={{ transform: open ? 'rotate(-98deg)' : 'rotate(0deg)', transformOrigin: '0px 58px' }}
            >
                <rect x="-3" y="55" width="6" height="50" rx="2" fill="#f2b705" />
                <path d="M-3 70 h6 M-3 84 h6 M-3 98 h6" stroke="#091540" strokeWidth="4" />
            </g>
        </g>
    );
}

function House({ lit }: { lit: boolean }) {
    return (
        <g transform={`translate(${AT[3]} 0)`}>
            <path d="M-34 30 L0 8 L34 30 V62 H-34 Z" fill="#1b2cc1" />
            {[-20, 6].map((x) => (
                <rect key={x} x={x} y="34" width="14" height="12" rx="2" fill={lit ? '#f2b705' : '#8f98dc'} />
            ))}
        </g>
    );
}

function Car({ color }: { color: string }) {
    return (
        <g transform="translate(-24 66)">
            <path
                d="M2 22 V14 q0-4 4-4 h6 l6-8 h14 l7 8 h4 q4 0 4 4 v8 z"
                fill={color}
                stroke="#fff"
                strokeWidth="1.5"
            />
            <path d="M15 10 l4-5 h5 v5 z M27 5 h4 l5 5 h-9 z" fill="#dfe7ff" />
            <circle cx="13" cy="23" r="5" fill="#091540" stroke="#fff" strokeWidth="2" />
            <circle cx="36" cy="23" r="5" fill="#091540" stroke="#fff" strokeWidth="2" />
        </g>
    );
}
