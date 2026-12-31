import { Form } from '@inertiajs/react';
import { useState } from 'react';

import { TextField } from '../../components/auth/Entrance';
import { copyText } from '../../components/copy';
import { Icon } from '../../components/icons';
import { Copied } from '../../components/integrations/Copied';
import { APPS } from '../../components/people/AskedApp';
import DoorSetup, { Beware, SecondPerson, Step, Works } from '../../components/people/DoorSetup';
import { DoorButton } from '../../components/people/OwnDoor';
import type { Way } from '../../components/people/door';

interface Props {
    way: Way;
    /** Where Microsoft sends people back to. */
    address: string;
    /** Whether Microsoft takes that address. */
    reachable: boolean;
}

export default function Microsoft(props: Props) {
    const { way, address } = props;
    return (
        <DoorSetup
            way={way}
            says="People come in with their work email, the one they use for Outlook and Teams."
            steps={<Steps key={`${way.organization.id}-${way.asked?.app_id}`} {...props} />}
            works={
                <Works
                    way={way}
                    origin={new URL(address).origin}
                    app={
                        <>
                            <span className="text-muted">ID</span> {way.on?.app_id}
                        </>
                    }
                    change={<Which way={way} />}
                    tryIt={<TryIt />}
                />
            }
        />
    );
}

/** The way there: register Tollgate, say which app it is, try it, and have it agreed to. */
function Steps({ way, address, reachable }: Props) {
    const [again, setAgain] = useState(false);
    const { asked } = way;
    const done = asked !== null && !again;
    return (
        <>
            {!reachable && (
                <Beware>
                    Microsoft sends people back only to an address that starts with https, or to a Tollgate they open at
                    localhost on their own computer. This one runs at{' '}
                    <span className="font-mono text-xs break-all">{new URL(address).origin}</span>. Give it an https
                    address first.
                </Beware>
            )}
            <Step number={1} title="Register Tollgate at Microsoft" done={done}>
                <Register address={address} />
            </Step>
            <Step
                number={2}
                title="Say which company and which app"
                done={done}
                onChange={() => setAgain(true)}
                says={asked ? `${asked.named}, ${asked.app_id}` : undefined}
            >
                <Which way={way} onSaved={() => setAgain(false)} />
            </Step>
            <Step
                number={3}
                title="Try it with your own account"
                later={!done}
                done={done && asked.tried}
                says="It works."
            >
                <p className="mb-4 text-sm text-muted">
                    You come straight back here. How you sign in stays as it is, and nobody else sees the button before
                    this worked.
                </p>
                <TryIt />
            </Step>
            <SecondPerson way={way} number={4} />
        </>
    );
}

function TryIt() {
    return (
        <>
            <DoorButton door="microsoft" href="/you/microsoft?from=setup">
                Sign in with Microsoft
            </DoorButton>
            <Trouble />
        </>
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

function Which({ way: { organization, on, asked }, onSaved }: { way: Way; onSaved?: () => void }) {
    return (
        <Form
            action={`/organizations/${organization.id}/microsoft`}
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
                            defaultValue={(asked ?? on)?.named}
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
                        defaultValue={(asked ?? on)?.app_id}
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
