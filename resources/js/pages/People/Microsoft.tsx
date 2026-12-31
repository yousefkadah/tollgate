import { Form, Link, router } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import Layout from '../../components/Layout';
import { TextField } from '../../components/auth/Entrance';
import { copyText } from '../../components/copy';
import { Icon } from '../../components/icons';
import { Copied } from '../../components/integrations/Copied';
import { Logo } from '../../components/logos';
import AskedApp, { APPS, type AskedFor, TakeBack } from '../../components/people/AskedApp';
import OwnMicrosoft, { MicrosoftButton } from '../../components/people/OwnMicrosoft';
import WorkRoad from '../../components/people/WorkRoad';

interface Setup {
    id: number;
    domain: string;
    /** The company's own ID at Microsoft, which Tollgate found by the domain. */
    company: string;
    /** The app that lets people in, once one does. */
    app_id: string | null;
    /** The one that is to take its place, once it was tried and agreed to. */
    asked: AskedFor | null;
}

interface Props {
    organization: { id: number; name: string };
    setup: Setup | null;
    /** Where Microsoft sends people back to. */
    address: string;
    /** Whether Microsoft takes that address. */
    reachable: boolean;
    /** Whether an identity provider in the settings is on. */
    in_settings: boolean;
    /** Whether another organization here has it. */
    elsewhere: boolean;
    /** How long Microsoft's word for someone holds. */
    hours: number;
    proven: { name: string; email: string } | null;
    connected: boolean;
    cannot_connect: string | null;
    /** Who signs in this way, by what turning it off means for them. */
    comes_in: { back_to_password: string[]; out: string[] } | null;
    /** Whether a second person has to agree to an app. */
    second_person: boolean;
}

export default function Microsoft(props: Props) {
    const { organization, setup, in_settings: inSettings, elsewhere } = props;
    return (
        <Layout title="Sign in with Microsoft">
            <div className="max-w-3xl">
                <Link href="/people" className="text-sm text-sign hover:underline">
                    People
                </Link>
                <div className="mt-2 mb-6 flex items-start gap-4">
                    <Logo service="microsoft" name="Microsoft" size="size-12" />
                    <div>
                        <h1 className="text-2xl font-semibold">Sign in with Microsoft</h1>
                        <p className="mt-1 text-sm text-muted">
                            People come in with their work email, the one they use for Outlook and Teams. Nobody is in
                            before you give them a role.
                        </p>
                    </div>
                </div>
                <div className="space-y-6">
                    <WorkRoad hours={props.hours} />
                    {inSettings ? (
                        <Told>
                            Whoever runs Tollgate set up another identity provider in its settings, and only one can be
                            on. Take the <code className="font-mono text-xs">TOLLGATE_SSO_</code> settings away to use
                            this one.
                        </Told>
                    ) : elsewhere ? (
                        <Told>Another organization in this Tollgate has its Microsoft connected. Only one can.</Told>
                    ) : setup?.app_id ? (
                        <Works {...props} setup={setup} />
                    ) : (
                        <Steps key={`${organization.id}-${setup?.asked?.app_id}`} {...props} />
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

/** The way there: register Tollgate, say which app it is, try it, and have it agreed to. */
function Steps({ organization, setup, address, reachable, second_person: second }: Props) {
    const [again, setAgain] = useState(false);
    const asked = setup?.asked ?? null;
    const done = asked !== null && !again;
    const tried = done && asked.tried;
    return (
        <>
            {!reachable && (
                <p role="alert" className="rounded-xl border border-amber bg-amber/10 px-4 py-3 text-sm">
                    Microsoft sends people back only to an address that starts with https, or to a Tollgate they open at
                    localhost on their own computer. This one runs at{' '}
                    <span className="font-mono text-xs break-all">{new URL(address).origin}</span>. Give it an https
                    address first.
                </p>
            )}
            <ol className="space-y-4">
                <Step number={1} title="Register Tollgate at Microsoft" done={done}>
                    <Register address={address} />
                </Step>
                <Step
                    number={2}
                    title="Say which company and which app"
                    done={done}
                    aside={
                        done && (
                            <button
                                type="button"
                                onClick={() => setAgain(true)}
                                className="text-sm font-medium text-sign hover:underline"
                            >
                                Change it
                            </button>
                        )
                    }
                    says={done ? `${asked.domain}, ${asked.app_id}` : undefined}
                >
                    <Which organization={organization.id} setup={setup} onSaved={() => setAgain(false)} />
                </Step>
                <Step number={3} title="Try it with your own account" later={!done} done={tried} says="It works.">
                    <p className="mb-4 text-sm text-muted">
                        You come straight back here. How you sign in stays as it is, and nobody else sees the button
                        before this worked.
                    </p>
                    <TryIt />
                </Step>
                {second && (
                    <Step number={4} title="A second person agrees" later={!tried}>
                        {asked && <AskedApp asked={asked} />}
                    </Step>
                )}
            </ol>
        </>
    );
}

function TryIt() {
    return (
        <>
            <MicrosoftButton href="/you/microsoft?from=setup">Sign in with Microsoft</MicrosoftButton>
            <Trouble />
        </>
    );
}

function Step({
    number,
    title,
    says,
    done = false,
    later = false,
    aside,
    children,
}: {
    number: number;
    title: string;
    /** What came of it, once it is done. */
    says?: string;
    done?: boolean;
    /** Whether something before it is missing. */
    later?: boolean;
    aside?: ReactNode;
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
                {aside}
            </div>
            {done && says && <p className="mt-1 pl-11 text-sm break-all text-muted">{says}</p>}
            {!done && !later && <div className="mt-4 sm:pl-11">{children}</div>}
        </li>
    );
}

function Register({ address }: { address: string }) {
    return (
        <div className="space-y-5 text-sm">
            <p className="text-muted">
                This happens once for the whole company. At Microsoft it takes the role Application Developer or a
                higher one.
            </p>
            <a
                href={APPS}
                target="_blank"
                rel="noreferrer"
                className="inline-flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 font-medium text-white shadow-sm hover:bg-sign-deep"
            >
                Open App registrations at Microsoft
            </a>
            <div>
                <p className="mb-2">
                    Press <Press>New registration</Press>, fill this in and press <Press>Register</Press>.
                </p>
                <ul className="divide-y divide-rule rounded-lg border border-rule">
                    <Copied label="Name" value="Tollgate" />
                    <Choose label="Supported account types" value="Single tenant only" />
                </ul>
            </div>
            <div>
                <p className="mb-2">
                    Open <Press>Authentication</Press>, press <Press>Add redirect URI</Press> and choose{' '}
                    <Press>Web</Press>.
                </p>
                <ul className="divide-y divide-rule rounded-lg border border-rule">
                    <Copied label="Redirect URI" value={address} />
                    <Choose label="Implicit grant and hybrid flows" value="ID tokens" box />
                </ul>
                <p className="mt-2 text-muted">Tick only ID tokens. Tollgate needs no password or secret of the app.</p>
            </div>
            <p>
                Then open <Press>Overview</Press> and copy the <Press>Application (client) ID</Press> for the next step.
            </p>
            <AskThem address={address} />
        </div>
    );
}

function Press({ children }: { children: string }) {
    return <span className="font-medium whitespace-nowrap">{children}</span>;
}

/** What to choose there, beside what to copy. */
function Choose({ label, value, box = false }: { label: string; value: string; box?: boolean }) {
    return (
        <li className="flex items-center gap-3 px-3 py-2">
            <span className="min-w-0 flex-1">
                <span className="block text-xs text-muted">{label}</span>
                <span className="block text-sm font-medium">{value}</span>
            </span>
            <span
                aria-hidden="true"
                className={`flex size-5 items-center justify-center border-2 border-sign ${box ? 'rounded bg-sign text-white' : 'rounded-full'}`}
            >
                {box ? <Icon name="check" className="size-3.5" /> : <span className="size-2.5 rounded-full bg-sign" />}
            </span>
        </li>
    );
}

/** The same in words, for whoever looks after the company's Microsoft. */
function AskThem({ address }: { address: string }) {
    const [copied, setCopied] = useState(false);
    const text = `Hi, please register an app for us in Microsoft Entra, so we can sign in to Tollgate with our work accounts:

1. App registrations, New registration. Name: Tollgate. Supported account types: Single tenant only.
2. Authentication, Add redirect URI, Web: ${address}
3. On the same page, under "Implicit grant and hybrid flows", tick "ID tokens" only.
4. Send me the "Application (client) ID" from the Overview page.

It needs no secret and no permission beyond signing people in. Thank you!`;
    return (
        <details className="rounded-lg border border-rule px-4 py-3">
            <summary className="cursor-pointer font-medium text-sign">
                Someone else looks after Microsoft? Send them this
            </summary>
            <p className="mt-3 text-sm whitespace-pre-wrap [overflow-wrap:anywhere]">{text}</p>
            <button
                type="button"
                onClick={() => void copyText(text).then(setCopied)}
                className="mt-3 inline-flex min-h-9 items-center gap-2 rounded-lg border border-rule px-3.5 text-sm font-medium hover:border-sign hover:text-sign"
            >
                <Icon name={copied ? 'check' : 'copy'} />
                {copied ? 'Copied' : 'Copy the message'}
            </button>
        </details>
    );
}

function Which({ organization, setup, onSaved }: { organization: number; setup: Setup | null; onSaved?: () => void }) {
    return (
        <Form
            action={`/organizations/${organization}/microsoft`}
            method="post"
            options={{ preserveScroll: true }}
            onSuccess={onSaved}
            className="max-w-lg space-y-4"
        >
            {({ errors, processing }) => (
                <>
                    <div>
                        <TextField
                            name="company"
                            label="Your work email"
                            defaultValue={setup?.domain}
                            placeholder="you@your-company.com"
                            autoComplete="off"
                            autoCapitalize="none"
                            spellCheck={false}
                            maxLength={255}
                            error={errors.company}
                        />
                        <p className="mt-1 text-xs text-muted">
                            Tollgate asks Microsoft which company has the part after the @. That is all it uses.
                        </p>
                    </div>
                    <TextField
                        name="app_id"
                        label="Application (client) ID"
                        defaultValue={(setup?.asked?.app_id ?? setup?.app_id) || undefined}
                        placeholder="1b2c3d4e-0000-0000-0000-000000000000"
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        maxLength={100}
                        error={errors.app_id}
                    />
                    <button
                        type="submit"
                        disabled={processing}
                        className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-5 text-sm font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                    >
                        Find my company
                        <Icon name="arrow" />
                    </button>
                </>
            )}
        </Form>
    );
}

/** What stays on Microsoft's own page when something is wrong, so Tollgate can't say it. */
const troubles: [code: string, fix: string][] = [
    ['AADSTS50011', 'The redirect URI isn’t the same as above. Copy it again, and check that you chose Web.'],
    ['AADSTS700016', 'The ID is of another app or another company. Copy the Application (client) ID again.'],
    ['AADSTS50105', 'The app is only for people it was given to. Add yourself under Enterprise apps, Tollgate.'],
];

function Trouble() {
    return (
        <details className="mt-4 text-sm">
            <summary className="cursor-pointer text-sign">Microsoft shows an error?</summary>
            <dl className="mt-3 divide-y divide-rule rounded-lg border border-rule">
                {troubles.map(([code, fix]) => (
                    <div key={code} className="px-3 py-2.5">
                        <dt className="font-mono text-xs text-muted">{code}</dt>
                        <dd>{fix}</dd>
                    </div>
                ))}
            </dl>
        </details>
    );
}

function Works({
    organization,
    setup,
    address,
    proven,
    connected,
    cannot_connect,
    comes_in,
    second_person: second,
}: Props & { setup: Setup }) {
    const origin = new URL(address).origin;
    const here = origin.startsWith('http://localhost');
    return (
        <>
            <Card icon="connected" title="It is on">
                <p className="mb-3 text-sm text-muted">
                    The login page has a button for everyone at <span className="font-medium">{setup.domain}</span>.
                    Whoever is new waits on{' '}
                    <Link href="/people" className="text-sign hover:underline">
                        People
                    </Link>{' '}
                    for a role from you.
                </p>
                <ul className="rounded-lg border border-rule">
                    <Copied label="Where they sign in" value={`${origin}/login`} />
                </ul>
                {here && (
                    <p className="mt-2 text-sm text-muted">
                        This address works only on your own computer. For your team, Tollgate has to run on a server.
                    </p>
                )}
            </Card>
            <Card icon="people" title="Your own sign-in">
                <OwnMicrosoft account={{ yours: connected, proven, refused: cannot_connect }} />
            </Card>
            <Card icon="edit" title="The app at Microsoft">
                <details key={setup.asked?.app_id} className="text-sm">
                    <summary className="cursor-pointer break-all">
                        <span className="text-muted">ID</span> {setup.app_id}
                        <span className="ml-3 font-medium text-sign">Change it</span>
                    </summary>
                    <p className="my-4 text-muted">
                        This one stays in use until you tried the other one
                        {second && ' and a second person agreed to it'}.
                    </p>
                    <Which organization={organization.id} setup={setup} />
                </details>
                {setup.asked && (
                    <div className="mt-4">
                        {setup.asked.tried ? <AskedApp asked={setup.asked} /> : <NotTried asked={setup.asked} />}
                    </div>
                )}
            </Card>
            <TurnOff id={setup.id} comesIn={comes_in!} />
        </>
    );
}

/** Another app someone asked for, which changes nothing before it was tried. */
function NotTried({ asked }: { asked: AskedFor }) {
    return (
        <div className="rounded-xl border border-amber bg-amber/10 p-4 text-sm">
            <p className="mb-3">
                Try <span className="font-mono text-xs break-all">{asked.app_id}</span> with your own account. Until it
                works, everything stays as it is.
            </p>
            <TryIt />
            <div className="mt-3">
                <TakeBack asked={asked} />
            </div>
        </div>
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

function TurnOff({ id, comesIn }: { id: number; comesIn: { back_to_password: string[]; out: string[] } }) {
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
            <h2 className="mb-2 font-semibold">Turn off signing in with Microsoft?</h2>
            <ul className="mb-4 list-disc space-y-1 pl-5">
                {back.length > 0 && <li>Back to their password: {names(back)}.</li>}
                {out.length > 0 && (
                    <li>
                        Out, until you turn it on again or whoever runs Tollgate gives them a password: {names(out)}.
                    </li>
                )}
                {back.length + out.length === 0 && <li>Nobody signs in with it yet.</li>}
                <li>Whoever waits for a role is forgotten.</li>
            </ul>
            <div className="flex flex-wrap gap-2">
                <button
                    type="button"
                    onClick={() => router.delete(`/microsoft/${id}`)}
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
