import { type FormEvent, useState } from 'react';

import { words } from '../../components/api';
import { TextField } from '../../components/auth/Entrance';
import { Icon } from '../../components/icons';
import { makeApp } from '../../components/integrations/manifest';
import DoorSetup, { Beware, SecondPerson, Step, Works } from '../../components/people/DoorSetup';
import { DoorButton } from '../../components/people/OwnDoor';
import type { Way } from '../../components/people/door';

interface Props {
    way: Way;
    /** The organization at GitHub that is most likely the company's. */
    suggested: string | null;
    /** Where the app that was asked for is put on it. */
    install: string | null;
    /** Whether the app was made for another address than this Tollgate has now. */
    moved: boolean;
    /** Where Tollgate runs. */
    origin: string;
}

export default function GitHub(props: Props) {
    const { way, origin } = props;
    return (
        <DoorSetup
            way={way}
            says="Developers come in with the account they already use for your code. Only members of your organization can."
            steps={<Steps key={`${way.organization.id}-${way.asked?.app_id}`} {...props} />}
            works={
                <>
                    {props.moved && !way.asked && <Moved origin={origin} />}
                    <Works
                        way={way}
                        origin={origin}
                        app={
                            <>
                                <a
                                    href={way.on?.page ?? undefined}
                                    target="_blank"
                                    rel="noreferrer"
                                    className="text-sign hover:underline"
                                >
                                    Open it at GitHub
                                </a>
                                <span className="ml-3 text-muted">ID</span> {way.on?.app_id}
                            </>
                        }
                        change={<Make way={way} suggested={way.on?.named ?? null} />}
                        tryIt={<TryIt install={props.install} />}
                    />
                </>
            }
        />
    );
}

/** The way there: GitHub makes the app, it goes on the organization, and someone agrees to it. */
function Steps({ way, suggested, install, moved, origin }: Props) {
    const [again, setAgain] = useState(false);
    const { asked } = way;
    const done = asked !== null && !again;
    return (
        <>
            {moved && done && <Moved origin={origin} />}
            <Step
                number={1}
                title="Let GitHub make the app"
                done={done}
                onChange={() => setAgain(true)}
                says={asked ? `It belongs to ${asked.named}.` : undefined}
            >
                <Make way={way} suggested={asked?.named ?? suggested} />
            </Step>
            <Step
                number={2}
                title="Install it, and try it with your own account"
                later={!done}
                done={done && asked.tried}
                says="It works."
            >
                <TryIt install={install} />
            </Step>
            <SecondPerson way={way} number={3} />
        </>
    );
}

function Moved({ origin }: { origin: string }) {
    return (
        <Beware>
            GitHub made this app for another address, so it can’t send people back to{' '}
            <span className="font-mono text-xs break-all">{origin}</span>. Let GitHub make a new one.
        </Beware>
    );
}

const presses = ['Create GitHub App', 'Install', 'Authorize'];

/** Asks for the organization's name, and takes the person to GitHub with everything filled in. */
function Make({ way, suggested }: { way: Way; suggested: string | null }) {
    const [login, setLogin] = useState(suggested ?? '');
    const [problem, setProblem] = useState('');
    const [busy, setBusy] = useState(false);
    async function go(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        setProblem('');
        setBusy(true);
        try {
            await makeApp(`/organizations/${way.organization.id}/github-sign-in`, { login });
        } catch (error) {
            setProblem(words(error));
        }
        setBusy(false);
    }
    return (
        <form onSubmit={(event) => void go(event)} className="max-w-xl space-y-5 text-sm">
            <div>
                <p className="mb-3">At GitHub you press three green buttons, one after another. Nothing to copy.</p>
                <ol className="flex flex-wrap items-center gap-2" aria-label="What you press at GitHub">
                    {presses.map((press, index) => (
                        <li key={press} className="flex items-center gap-2">
                            {index > 0 && <Icon name="arrow" className="size-4 text-muted" />}
                            <span className="rounded-md bg-[#1f883d] px-3 py-1 text-xs font-semibold text-white">
                                {press}
                            </span>
                        </li>
                    ))}
                </ol>
                <p className="mt-3 text-muted">
                    That takes an owner of the organization. The app is private to it. It sees who is a member and their
                    email address, and none of your code.
                </p>
            </div>
            <div className="max-w-sm">
                <TextField
                    name="login"
                    label="Your organization at GitHub"
                    value={login}
                    onChange={(event) => setLogin(event.target.value)}
                    placeholder="your-company"
                    autoComplete="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    maxLength={100}
                    error={problem || undefined}
                />
                <p className="mt-1 text-xs text-muted">
                    The name in the address of its repositories, as in github.com/your-company.
                </p>
            </div>
            <button
                type="submit"
                disabled={busy}
                className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-5 font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
            >
                {busy ? 'Opening…' : 'Go to GitHub'}
                <Icon name="arrow" />
            </button>
        </form>
    );
}

function TryIt({ install }: { install: string | null }) {
    return (
        <div className="space-y-4 text-sm">
            <p className="text-muted">
                GitHub made the app. Press Install there, then Authorize, and you come straight back here. How you sign
                in stays as it is, and nobody else sees the button before this worked.
            </p>
            <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
                {install && (
                    <a
                        href={install}
                        className="inline-flex min-h-11 items-center gap-2 rounded-lg bg-sign px-5 font-medium text-white shadow-sm hover:bg-sign-deep"
                    >
                        Install it at GitHub
                        <Icon name="arrow" />
                    </a>
                )}
                <DoorButton door="github" href="/you/github?from=setup">
                    It is installed, try it
                </DoorButton>
            </div>
        </div>
    );
}
