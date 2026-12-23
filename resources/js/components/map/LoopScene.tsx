import type { ReactNode } from 'react';

import {
    Checker,
    Gate,
    Label,
    LoopMark,
    type Mood,
    type PacketKind,
    Packets,
    type PathState,
    Person,
    Platform,
    type Point,
    Ring,
    Robot,
    Room,
    type Sign,
    TestsWall,
    type Tone,
    Way,
} from './drawing';

/** The places of the loop: where a run can be, and what it is made of. */
export const places = {
    project: [-13, 6],
    model: [-6, 13],
    agent: [-6, 6],
    gate: [-6, -6],
    checks: [6, -6],
    you: [6, 6],
    host: [13, 6],
} satisfies Record<string, Point>;

export type Place = keyof typeof places;

const ways = {
    seal: [
        [-11.4, 6],
        [-8.3, 6],
    ],
    talk: [
        [-6, 8.3],
        [-6, 11.4],
    ],
    patch: [
        [-6, 3.2],
        [-6, -3.4],
    ],
    through: [
        [-4.4, -6],
        [3, -6],
    ],
    result: [
        [6, -3],
        [6, 3.8],
    ],
    back: [
        [3.8, 6],
        [-3, 6],
    ],
    ship: [
        [8, 6],
        [11.3, 6],
    ],
    /** A run without checks goes from the gate straight to the person. */
    read: [
        [-4, -4],
        [2.6, 2.6],
    ],
} satisfies Record<string, [Point, Point]>;

export type LoopWay = keyof typeof ways;

export interface Movement {
    way: LoopWay;
    kind: PacketKind;
    /** Whether it goes back and forth. */
    both?: boolean;
}

export interface LoopSceneProps {
    names: {
        project: string;
        /** When it isn't one agent's. */ model?: string;
        agent: string;
        person: string;
        host: string;
    };
    /** Where the agent works. */
    room: string;
    hostSign: Sign;
    /** What this run's mode uses. An analysis has no checks and delivers nothing. */
    checked: boolean;
    delivers: boolean;
    lit: Partial<Record<Place, Tone>>;
    paths: Partial<Record<LoopWay, PathState>>;
    moving: Movement[];
    agent: Mood;
    /** How many agents work on it. A few of them stand for the rest. */
    crew?: number;
    /** The wall between whoever writes the tests and whoever writes the code, shut once there are tests. */
    wall?: 'open' | 'shut';
    waitedFor: boolean;
    gate: 'idle' | 'open' | 'bad';
    checks: 'off' | 'busy' | 'passed' | 'bad';
    centre: { title: string; note: string; again: boolean } | null;
    children?: ReactNode;
}

/** Where the others of a team stand, behind the first. */
const beside: Point[] = [
    [-58, -20],
    [58, -20],
];

/**
 * Whoever writes the tests, behind a wall from whoever writes the code. Once it is shut, only the
 * code is still being worked on.
 */
function Apart({ mood, shut, others }: { mood: Mood; shut: boolean; others: boolean }) {
    return (
        <>
            <Robot at={places.agent} mood={shut ? 'rest' : mood} scale={0.85} by={[-50, -50]} />
            {others && <Robot at={places.agent} mood={shut ? mood : 'rest'} scale={0.7} by={[92, -36]} />}
            <TestsWall at={places.agent} by={[0, -20]} shut={shut} />
            <Robot at={places.agent} mood={shut ? mood : 'rest'} scale={0.85} by={[46, 4]} />
        </>
    );
}

const order: LoopWay[] = ['seal', 'talk', 'patch', 'through', 'result', 'read', 'back', 'ship'];

/** The loop one change goes round: the agent, the gate, the checks and the person who decides. */
export function LoopScene(props: LoopSceneProps) {
    const { names, room, hostSign, checked, delivers, lit, paths, moving, centre } = props;
    const used = (way: LoopWay) => {
        if (way === 'read') return !checked;
        if (way === 'through' || way === 'result') return checked;
        return delivers || (way !== 'back' && way !== 'ship');
    };
    return (
        <>
            <Room at={places.agent} size={4} name={room} tone={lit.agent} />
            {checked && <Room at={places.checks} size={4} name="Clean room" tone={lit.checks} />}
            {centre && <LoopMark at={[-1.1, -1.1]} {...centre} />}
            {order.filter(used).map((way) => (
                <Way key={way} from={ways[way][0]} to={ways[way][1]} state={paths[way] ?? 'idle'} />
            ))}
            {(Object.keys(lit) as Place[]).map((place) => {
                const tone = lit[place];
                return tone && <Ring key={place} at={places[place]} tone={tone} />;
            })}
            <Platform at={places.project} sign="folder" lit={!!lit.project} />
            <Label at={places.project} dy={28}>
                {names.project}
            </Label>
            <Gate at={places.gate} state={props.gate} />
            <Label at={places.gate} dx={84} dy={-12}>
                Tollgate
            </Label>
            {checked && (
                <>
                    <Checker at={places.checks} state={props.checks} />
                    <Label at={places.checks} dy={36}>
                        Your checks
                    </Label>
                </>
            )}
            {props.wall ? (
                <Apart mood={props.agent} shut={props.wall === 'shut'} others={(props.crew ?? 2) > 2} />
            ) : (
                <>
                    {beside.slice(0, (props.crew ?? 1) - 1).map((by) => (
                        <Robot key={by[0]} at={places.agent} mood={props.agent} scale={0.7} by={by} />
                    ))}
                    <Robot at={places.agent} mood={props.agent} />
                </>
            )}
            <Label at={places.agent} dy={26}>
                {names.agent}
            </Label>
            <Platform at={places.model} sign="model" lit={moving.some((item) => item.way === 'talk')} />
            <Label at={places.model} dy={28}>
                {names.model ?? 'Its model'}
            </Label>
            <Person at={places.you} waitedFor={props.waitedFor} />
            <Label at={places.you} dy={26} tone={props.waitedFor ? 'you' : undefined}>
                {names.person}
            </Label>
            {delivers && (
                <>
                    <Platform at={places.host} sign={hostSign} lit={!!lit.host} />
                    <Label at={places.host} dy={28}>
                        {names.host}
                    </Label>
                </>
            )}
            {moving.map(({ way, kind, both }) => (
                <Packets key={`${way}-${kind}`} from={ways[way][0]} to={ways[way][1]} kind={kind} both={both} />
            ))}
            {props.children}
        </>
    );
}

/** A name short enough for a label. */
export const short = (name: string, most = 17) => (name.length > most ? `${name.slice(0, most - 1)}…` : name);

/** Where delivered changes go, by the project's code host. */
export const hostNames: Record<string, string> = {
    local: 'Your folder',
    github: 'GitHub',
    gitlab: 'GitLab',
    azure_devops: 'Azure DevOps',
    bitbucket: 'Bitbucket',
};

/** How long ago `at` was, as a length of time: `40 s`, `6 min`, `2 h`. */
export function lasting(at: string): string {
    const seconds = Math.max(0, Math.round((Date.now() - new Date(at).getTime()) / 1000));
    return inWords(seconds);
}

export function inWords(seconds: number): string {
    if (seconds < 60) return `${seconds} s`;
    if (seconds < 3600) return `${Math.floor(seconds / 60)} min`;
    if (seconds < 2 * 86400) return `${Math.floor(seconds / 3600)} h`;
    return `${Math.floor(seconds / 86400)} days`;
}
