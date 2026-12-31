import { Form, usePoll } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Entrance, { TextField, card, primary } from '../../components/auth/Entrance';
import { Icon, type IconName } from '../../components/icons';
import { Doors } from '../../components/people/RoleCards';
import { type Door, type Shown, account, doorNames } from '../../components/people/door';
import { type May, aRole } from '../../components/people/roles';

interface Props {
    state: 'waits' | 'code' | 'in' | 'turned_away';
    organization: string;
    door: Door;
    person: Shown;
    /** Who can give them a role. */
    in_charge: string[];
    /** Whoever agreed to their role and has a code for them. */
    code_from: string | null;
    may: May | null;
}

const LOOK_AGAIN_MS = 10_000;

const said: Record<Props['state'], { icon: IconName; title: (organization: string, door: Door) => string }> = {
    waits: { icon: 'waiting', title: (_, door) => `${doorNames[door]} knows you. Now you need a role` },
    code: { icon: 'key', title: () => 'One code, and you are in' },
    in: { icon: 'connected', title: (organization) => `You are in ${organization}` },
    turned_away: { icon: 'blocked', title: (organization) => `${organization} didn’t let you in` },
};

/** Where someone who signed in with a company account waits for a role. */
export default function Welcome(props: Props) {
    const { state, organization, door, person, in_charge: inCharge, code_from: from, may } = props;
    usePoll(LOOK_AGAIN_MS, { only: ['state', 'code_from', 'may'] });
    const { icon, title } = said[state];
    return (
        <Entrance
            title="Almost in"
            aside={
                <>
                    <h2 className="max-w-md text-4xl leading-tight font-semibold break-words">
                        Welcome, {person.name}
                    </h2>
                    <p className="mt-4 max-w-md text-white/80">
                        AI agents write code here, inside limits people set. What you may do depends on your role.
                    </p>
                </>
            }
        >
            <div className={`${card} space-y-5`} aria-live="polite">
                <div className="flex items-start gap-3">
                    <span
                        className={`flex size-10 shrink-0 items-center justify-center rounded-full ${
                            state === 'in' ? 'bg-sign text-white' : 'bg-amber text-ink'
                        }`}
                    >
                        <Icon name={icon} className="size-5" />
                    </span>
                    <div className="min-w-0">
                        <h1 className="text-xl font-semibold break-words">{title(organization, door)}</h1>
                        <p className="mt-0.5 text-sm break-all text-muted">{account(person)}</p>
                    </div>
                </div>
                {state === 'waits' && (
                    <Says>
                        {inCharge.length > 0
                            ? `${new Intl.ListFormat('en', { type: 'disjunction' }).format(inCharge)} can give you one, and sees that you are here.`
                            : `Whoever is in charge at ${organization} sees that you are here and can give you one.`}{' '}
                        This page goes on by itself. You can also close it and sign in again later.
                    </Says>
                )}
                {state === 'turned_away' && (
                    <Says>
                        You see nothing of {organization} here. If that is a mistake, talk to whoever asked you to sign
                        in.
                    </Says>
                )}
                {state === 'code' && (
                    <>
                        <Says>
                            {from ?? 'A second person'} agreed that you join
                            {may && ` as ${aRole(may.role)}`} and has a code for you. If they didn’t tell you, ask them.
                        </Says>
                        {may && <Doors may={may} narrow />}
                        <Form action="/welcome" method="post" className="space-y-4">
                            {({ errors, processing }) => (
                                <>
                                    <TextField
                                        name="code"
                                        label="Their code"
                                        autoComplete="off"
                                        autoCapitalize="none"
                                        spellCheck={false}
                                        placeholder="xxxxx-xxxxx"
                                        error={errors.code}
                                    />
                                    <button type="submit" disabled={processing} className={primary}>
                                        Come in
                                        <Icon name="arrow" />
                                    </button>
                                </>
                            )}
                        </Form>
                    </>
                )}
                {state === 'in' && (
                    <Form action="/welcome" method="post">
                        {({ processing }) => (
                            <button type="submit" disabled={processing} className={primary}>
                                Open Tollgate
                                <Icon name="arrow" />
                            </button>
                        )}
                    </Form>
                )}
                <p className="border-t border-rule pt-4 text-sm text-muted">
                    Not you?{' '}
                    <a
                        href={`/auth/${door}/redirect?other=true`}
                        className="font-medium text-sign underline-offset-4 hover:underline"
                    >
                        Use another account
                    </a>
                </p>
            </div>
        </Entrance>
    );
}

function Says({ children }: { children: ReactNode }) {
    return <p className="text-sm">{children}</p>;
}
