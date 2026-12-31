import { Link, router } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import Layout from '../Layout';
import { Icon } from '../icons';
import { Copied } from '../integrations/Copied';
import { Logo } from '../logos';
import AskedApp, { TakeBack } from './AskedApp';
import OwnDoor from './OwnDoor';
import WorkRoad from './WorkRoad';
import { type Way, doorNames } from './door';

/** The page where someone in charge lets people in with one service, or turns that off. */
export default function DoorSetup({
    way,
    says,
    steps,
    works,
}: {
    way: Way;
    says: string;
    /** The way there, while nobody comes in with it. */
    steps: ReactNode;
    /** Its settings, once they do. */
    works: ReactNode;
}) {
    const name = doorNames[way.door];
    return (
        <Layout title={`Sign in with ${name}`}>
            <div className="max-w-3xl">
                <Link href="/people" className="text-sm text-sign hover:underline">
                    People
                </Link>
                <div className="mt-2 mb-6 flex items-start gap-4">
                    <Logo service={way.door} name={name} size="size-12" />
                    <div>
                        <h1 className="text-2xl font-semibold">Sign in with {name}</h1>
                        <p className="mt-1 text-sm text-muted">{says} Nobody is in before you give them a role.</p>
                    </div>
                </div>
                <div className="space-y-6">
                    <WorkRoad door={way.door} hours={way.hours} />
                    {way.in_settings ? (
                        <Told>
                            Whoever runs Tollgate set up another identity provider in its settings, and only one can be
                            on. Take the <code className="font-mono text-xs">TOLLGATE_SSO_</code> settings away to use
                            this one.
                        </Told>
                    ) : way.elsewhere ? (
                        <Told>
                            Another organization in this Tollgate uses {name}, or is setting it up. Only one can. If
                            nobody finishes that, you can start a day later.
                        </Told>
                    ) : way.on ? (
                        works
                    ) : (
                        <ol className="space-y-4">{steps}</ol>
                    )}
                </div>
            </div>
        </Layout>
    );
}

function Told({ children }: { children: ReactNode }) {
    return (
        <p className="flex items-start gap-2 rounded-xl border border-rule bg-white px-4 py-3 text-sm">
            <Icon name="key" className="mt-0.5 size-4 shrink-0 text-sign" />
            <span>{children}</span>
        </p>
    );
}

/** Something that has to be put right first. */
export function Beware({ children }: { children: ReactNode }) {
    return (
        <p role="alert" className="rounded-xl border border-amber bg-amber/10 px-4 py-3 text-sm">
            {children}
        </p>
    );
}

export function Step({
    number,
    title,
    says,
    done = false,
    later = false,
    onChange,
    children,
}: {
    number: number;
    title: string;
    /** What came of it, once it is done. */
    says?: string;
    done?: boolean;
    /** Whether something before it is missing. */
    later?: boolean;
    /** Opens it again. */
    onChange?: () => void;
    children: ReactNode;
}) {
    return (
        <li
            aria-label={title}
            className={`rounded-2xl border p-5 ${later ? 'border-dashed border-rule' : 'border-rule bg-white shadow-sm'}`}
        >
            <div className="flex items-center gap-3">
                <span
                    aria-hidden="true"
                    className={`flex size-8 shrink-0 items-center justify-center rounded-full text-sm font-semibold ${
                        done ? 'bg-tint text-sign' : later ? 'border border-rule text-muted' : 'bg-sign text-white'
                    }`}
                >
                    {done ? <Icon name="check" /> : number}
                </span>
                <h2 className={`min-w-0 flex-1 font-semibold ${later ? 'text-muted' : ''}`}>{title}</h2>
                {done && onChange && (
                    <button type="button" onClick={onChange} className="text-sm font-medium text-sign hover:underline">
                        Change it
                    </button>
                )}
            </div>
            {done && says && <p className="mt-1 pl-11 text-sm break-all text-muted">{says}</p>}
            {!done && !later && <div className="mt-4 sm:pl-11">{children}</div>}
        </li>
    );
}

/** The last step, where several people work. */
export function SecondPerson({ way, number }: { way: Way; number: number }) {
    if (!way.second_person) return null;
    return (
        <Step number={number} title="A second person agrees" later={!way.asked?.tried}>
            {way.asked && <AskedApp asked={way.asked} />}
        </Step>
    );
}

/** What there is to say and to change once people come in with it. */
export function Works({
    way,
    origin,
    app,
    change,
    tryIt,
}: {
    way: Way;
    /** Where Tollgate runs. */
    origin: string;
    /** What names the app that is in use. */
    app: ReactNode;
    /** The way to put another one in its place. */
    change: ReactNode;
    tryIt: ReactNode;
}) {
    const { door, asked } = way;
    const on = way.on!;
    return (
        <>
            <Card icon="connected" title="It is on">
                <p className="mb-3 text-sm text-muted">
                    The login page has a button for everyone {door === 'github' ? 'in' : 'at'}{' '}
                    <span className="font-medium">{on.named}</span>. Whoever is new waits on{' '}
                    <Link href="/people" className="text-sign hover:underline">
                        People
                    </Link>{' '}
                    for a role from you.
                </p>
                <ul className="rounded-lg border border-rule">
                    <Copied label="Where they sign in" value={`${origin}/login`} />
                </ul>
                {origin.startsWith('http://localhost') && (
                    <p className="mt-2 text-sm text-muted">
                        This address works only on your own computer. For your team, Tollgate has to run on a server.
                    </p>
                )}
            </Card>
            <Card icon="people" title="Your own sign-in">
                <OwnDoor door={door} account={way.account} />
            </Card>
            <Card icon="edit" title={`The app at ${doorNames[door]}`}>
                <p className="text-sm break-all">{app}</p>
                <details key={asked?.app_id} className="mt-3 text-sm">
                    <summary className="w-fit cursor-pointer font-medium text-sign">Change it</summary>
                    <p className="my-4 text-muted">
                        This one stays in use until you tried the other one
                        {way.second_person && ' and a second person agreed to it'}.
                    </p>
                    {change}
                </details>
                {asked && (
                    <div className="mt-4">
                        {asked.tried ? (
                            <AskedApp asked={asked} />
                        ) : (
                            // Another app someone asked for changes nothing before it was tried.
                            <div className="rounded-xl border border-amber bg-amber/10 p-4 text-sm">
                                <p className="mb-3">
                                    Try the other one,{' '}
                                    <span className="font-mono text-xs break-all">{asked.app_id}</span>, with your own
                                    account. Until it works, everything stays as it is.
                                </p>
                                {tryIt}
                                <div className="mt-3">
                                    <TakeBack asked={asked} />
                                </div>
                            </div>
                        )}
                    </div>
                )}
            </Card>
            <TurnOff id={on.id} name={doorNames[door]} comesIn={on.comes_in} />
        </>
    );
}

function Card({
    icon,
    title,
    children,
}: {
    icon: 'connected' | 'people' | 'edit';
    title: string;
    children: ReactNode;
}) {
    return (
        <section aria-label={title} className="rounded-2xl border border-rule bg-white p-5 shadow-sm">
            <h2 className="mb-3 flex items-center gap-2.5 font-semibold">
                <span className="flex size-8 items-center justify-center rounded-lg bg-tint text-sign">
                    <Icon name={icon} />
                </span>
                {title}
            </h2>
            {children}
        </section>
    );
}

function TurnOff({
    id,
    name,
    comesIn,
}: {
    id: number;
    name: string;
    comesIn: { back_to_password: string[]; out: string[] };
}) {
    const [asking, setAsking] = useState(false);
    if (!asking) {
        return (
            <button type="button" onClick={() => setAsking(true)} className="text-sm text-stop hover:underline">
                Turn it off
            </button>
        );
    }
    const { back_to_password: back, out } = comesIn;
    return (
        <section aria-label="Turn it off" className="rounded-2xl border border-stop/40 bg-stop/5 p-5 text-sm">
            <h2 className="mb-2 font-semibold">Turn off signing in with {name}?</h2>
            <ul className="mb-4 list-disc space-y-1 pl-5">
                {back.length > 0 && <li>Back to their password: {names(back)}.</li>}
                {out.length > 0 && (
                    <li>
                        Out, until you turn it on again or whoever runs Tollgate gives them a password: {names(out)}.
                    </li>
                )}
                {back.length + out.length === 0 && <li>Nobody signs in with it yet.</li>}
                <li>Whoever came with it and waits for a role is forgotten.</li>
            </ul>
            <div className="flex flex-wrap gap-2">
                <button
                    type="button"
                    onClick={() => router.delete(`/sign-in-apps/${id}`)}
                    className="min-h-10 rounded-lg bg-stop px-4 font-medium text-white hover:opacity-90"
                >
                    Turn it off
                </button>
                <button
                    type="button"
                    onClick={() => setAsking(false)}
                    className="min-h-10 rounded-lg px-4 text-muted hover:text-ink"
                >
                    Keep it on
                </button>
            </div>
        </section>
    );
}

const names = (all: string[]) => new Intl.ListFormat('en').format(all);
