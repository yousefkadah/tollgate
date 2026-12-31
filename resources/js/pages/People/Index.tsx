import { Form, Link, router } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import CommandBox from '../../components/CommandBox';
import Layout from '../../components/Layout';
import { Icon, type IconName } from '../../components/icons';
import { Logo } from '../../components/logos';
import Arrivals, { type Arrival } from '../../components/people/Arrivals';
import AskedApp, { type AskedFor } from '../../components/people/AskedApp';
import { CodeCard, Halves, type NewCode, type YourRole, YourNewRole } from '../../components/people/Codes';
import { PersonMark } from '../../components/people/Person';
import { Doors, RolePicker, WayIn } from '../../components/people/RoleCards';
import { type Door, type DoorState, account, doorAction, doorNames } from '../../components/people/door';
import { type May, type Role, aRole, roleNames, roleNotes } from '../../components/people/roles';
import { ago } from '../../components/progress';

interface Token {
    id: number;
    name: string;
    expires_at: string | null;
}

interface Member {
    id: number;
    user_id: number;
    name: string;
    /** Only for whoever is in charge, and one's own. */
    email: string | null;
    you: boolean;
    role: Role;
    joined: string;
    signed_in: string | null;
    single_sign_on: boolean;
    /** The company account they come in with. */
    door: Door | null;
    /** Only for whoever is in charge, and one's own. */
    two_steps: boolean | null;
    tokens: Token[];
    /** Only for those who see every project. */
    limited_projects: number | null;
}

interface Waiting {
    id: number;
    email: string;
    /** A member who gets another role, rather than someone new. */
    member: string | null;
    /** Someone who signed in with a company account and gets a first role. */
    arrived: { door: Door; name: string; login: string | null; guest: boolean } | null;
    from: Role | null;
    role: Role;
    state: 'asked' | 'open';
    expired: boolean;
    until: string;
    asked_by: string;
    /** Someone agreed and nobody made the link yet. */
    wants_link: boolean;
    /** Whoever agreed, who has the code the person needs. */
    agreed_by: string | null;
    may_make_code: boolean;
    yours: boolean;
    may_approve: boolean;
    may_share: boolean;
}

interface Organization {
    id: number;
    name: string;
    alone: boolean;
    single_sign_on: boolean;
    may_manage: boolean;
    members: Member[];
    /** How many of its projects only some people see. */
    limited: number;
    /** Which roles take a second person's word: for someone new, and for someone who has each role. */
    second_person: { new: Role[]; members: Record<Role, Role[]> };
    invitations: Waiting[];
    /** The company accounts people can come in with. Nothing where one can't be set up. */
    doors: Record<Door, DoorState | null> | null;
    /** The apps for that which wait for a second person, for whoever could be that. */
    asked_apps: AskedFor[];
    /** Whether someone new can come in by a link. */
    invites: boolean;
    arrivals: Arrival[];
    your_role: YourRole | null;
}

interface NewLink {
    id: number;
    email: string;
    link: string;
    until: string;
    /** Whether they also need the code of whoever agreed. */
    code_from: boolean;
}

const day = (at: string) => new Date(at).toLocaleDateString([], { dateStyle: 'medium' });

export default function Index({
    organizations,
    roles,
    link,
    code,
}: {
    organizations: Organization[];
    roles: May[];
    link: NewLink | null;
    code: NewCode | null;
}) {
    return (
        <Layout title="People">
            <div className="mb-6 max-w-3xl">
                <h1 className="text-2xl font-semibold">People</h1>
                <p className="mt-2 text-sm text-muted">
                    Who works with agents here, and what each of them may do. Nobody gives anyone a say in changes,
                    rules or people alone once several people work here.
                </p>
            </div>

            {link && <LinkCard link={link} />}
            {code && <CodeCard code={code} />}

            {organizations.map((organization) => (
                <Group
                    key={organization.id}
                    organization={organization}
                    roles={roles}
                    named={organizations.length > 1}
                />
            ))}
        </Layout>
    );
}

/** A new invitation's link, on the one page that shows it. */
function LinkCard({ link }: { link: NewLink }) {
    const subject = encodeURIComponent('Join me in Tollgate');
    const body = encodeURIComponent(
        `This link lets you into our Tollgate, where we decide what AI coding agents may do. It works once, until ${day(link.until)}:\n\n${link.link}\n${
            link.code_from ? '\nIt asks for a code, which a second person here tells you themselves.\n' : ''
        }`,
    );
    return (
        <section
            aria-label="The link to send"
            className="mb-8 rounded-2xl border-2 border-amber bg-white p-5 shadow-sm"
        >
            <div className="mb-4 flex items-start gap-3">
                <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-amber text-ink">
                    <Icon name="chain" className="size-5" />
                </span>
                <div className="min-w-0">
                    <h2 className="font-semibold">Send this link to {link.email}</h2>
                    <p className="text-sm text-muted">
                        It is shown only now. It works once, until {day(link.until)}, and only for that address.
                    </p>
                </div>
            </div>
            <CommandBox command={link.link} />
            {link.code_from && (
                <div className="mt-4">
                    <Halves you="link" person={link.email} />
                </div>
            )}
            <a
                href={`mailto:${encodeURIComponent(link.email)}?subject=${subject}&body=${body}`}
                className="mt-3 inline-flex min-h-10 items-center gap-2 rounded-lg border border-rule px-4 text-sm font-medium hover:border-sign hover:text-sign"
            >
                <Icon name="mail" />
                Write an email with it
            </a>
        </section>
    );
}

function Group({ organization, roles, named }: { organization: Organization; roles: May[]; named: boolean }) {
    const { members, invitations, may_manage: manages } = organization;
    const [inviting, setInviting] = useState(false);
    const asks = invitations.filter((one) => one.state === 'asked');
    const open = invitations.filter((one) => one.state === 'open');
    return (
        <section aria-label={organization.name} className="mb-10">
            <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
                <h2 className="text-lg font-semibold">
                    {named ? organization.name : members.length === 1 ? '1 person' : `${members.length} people`}
                </h2>
                {manages && organization.invites && !inviting && (
                    <button
                        type="button"
                        onClick={() => setInviting(true)}
                        className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 text-sm font-medium text-white shadow-sm hover:bg-sign-deep"
                    >
                        <Icon name="plus" />
                        Invite someone
                    </button>
                )}
            </div>

            {manages && organization.single_sign_on && (
                <Note icon="key">
                    People join through your identity provider, and its groups give them their role at every sign-in.
                    You can still remove someone here at once.
                </Note>
            )}
            {manages && organization.alone && !organization.single_sign_on && !inviting && (
                <Note icon="people">
                    You work alone, so your word is enough for everything. From the moment a second person joins, rules,
                    new roles and new model addresses take two people, also if that person leaves later.
                </Note>
            )}

            {organization.doors && <CompanyAccounts states={organization.doors} invites={organization.invites} />}

            {organization.your_role && (
                <YourNewRole
                    offered={organization.your_role}
                    may={roles.find((may) => may.role === organization.your_role!.role)!}
                />
            )}

            {inviting && <Invite organization={organization} roles={roles} close={() => setInviting(false)} />}

            <Arrivals arrivals={organization.arrivals} roles={roles} second={organization.second_person.new} />

            {asks.length + organization.asked_apps.length > 0 && (
                <Waits title="Wait for a second person">
                    {organization.asked_apps.map((app) => (
                        <li key={app.id}>
                            <AskedApp asked={app} />
                        </li>
                    ))}
                    {asks.map((one) => (
                        <Asked key={one.id} asked={one} may={roles.find((may) => may.role === one.role)!} />
                    ))}
                </Waits>
            )}
            {open.length > 0 && (
                <Waits title="On their way">
                    {open.map((one) => (
                        <OpenOne key={one.id} open={one} />
                    ))}
                </Waits>
            )}

            <ul className="grid grid-cols-1 gap-3 lg:grid-cols-2">
                {members.map((member) => (
                    <MemberCard key={member.id} member={member} organization={organization} roles={roles} />
                ))}
            </ul>
        </section>
    );
}

function Note({ icon, children }: { icon: 'key' | 'people'; children: ReactNode }) {
    return (
        <p className="mb-4 flex items-start gap-2 rounded-xl border border-rule bg-white px-4 py-3 text-sm">
            <Icon name={icon} className="mt-0.5 size-4 shrink-0 text-sign" />
            <span>{children}</span>
        </p>
    );
}

const offers: Record<Door, string> = {
    microsoft: 'Does your team use Microsoft 365? Then they can come in with their work email.',
    github: 'Do your developers use GitHub? Then they can come in with the account they have there.',
};

/** The ways in with a company account, and what is left to do for each. */
function CompanyAccounts({ states, invites }: { states: Record<Door, DoorState | null>; invites: boolean }) {
    const doors = (Object.keys(offers) as Door[]).flatMap((door) => {
        const state = states[door];
        return state ? [{ door, state, name: doorNames[door] }] : [];
    });
    if (doors.length === 0) return null;
    return (
        <ul className="mb-4 divide-y divide-rule rounded-xl border border-rule bg-white text-sm">
            {doors.map(({ door, state, name }) => (
                <li key={door} className="flex flex-wrap items-center gap-3 px-4 py-3">
                    <Logo service={door} name="" size="size-5" bare />
                    <p className="min-w-0 flex-1 basis-64">
                        {state === 'on'
                            ? `People ${invites ? 'can sign in' : 'sign in'} with their ${name} account. Whoever is new shows up here${invites ? '.' : ', and gets no password.'}`
                            : state === 'waits'
                              ? `Signing in with ${name} works. Everyone can use it once a second person agrees.`
                              : state === 'untried'
                                ? `${name} is set up. Try it once with your own account.`
                                : offers[door]}
                    </p>
                    <Link href={`/people/${door}`} className="font-medium text-sign hover:underline">
                        {doorAction[state]}
                        <span className="sr-only"> for {name}</span>
                    </Link>
                </li>
            ))}
        </ul>
    );
}

function Waits({ title, children }: { title: string; children: ReactNode }) {
    return (
        <div className="mb-5">
            <h3 className="mb-2 text-sm font-semibold text-muted">{title}</h3>
            <ul className="space-y-3">{children}</ul>
        </div>
    );
}

function Invite({ organization, roles, close }: { organization: Organization; roles: May[]; close: () => void }) {
    const [role, setRole] = useState<Role>('engineer');
    const second = organization.second_person.new.includes(role);
    const may = roles.find((one) => one.role === role)!;
    return (
        <Form
            action={`/organizations/${organization.id}/invitations`}
            method="post"
            onSuccess={close}
            className="mb-6 rounded-2xl border border-rule bg-white p-5 shadow-sm"
        >
            {({ errors, processing }) => (
                <div className="space-y-5">
                    <div className="max-w-md">
                        <label htmlFor={`email-${organization.id}`} className="mb-1 block text-sm font-medium">
                            Their email address
                        </label>
                        <input
                            id={`email-${organization.id}`}
                            name="email"
                            type="email"
                            required
                            autoFocus
                            autoComplete="off"
                            className="w-full rounded-lg border border-rule px-3 py-2 focus:border-sign"
                        />
                        {errors.email && <p className="mt-1 text-sm text-stop">{errors.email}</p>}
                    </div>
                    <RolePicker name="role" roles={roles} value={role} onChange={setRole} />
                    <Doors may={may} />
                    <div className="rounded-xl bg-paper/60 p-4">
                        <WayIn role={role} second={second} />
                    </div>
                    <div className="flex flex-wrap gap-2">
                        <button
                            type="submit"
                            disabled={processing}
                            className="flex min-h-10 items-center gap-2 rounded-lg bg-sign px-5 text-sm font-medium text-white shadow-sm hover:bg-sign-deep disabled:opacity-60"
                        >
                            <Icon name={second ? 'send' : 'chain'} />
                            {second ? 'Ask for it' : 'Make their link'}
                        </button>
                        <button
                            type="button"
                            onClick={close}
                            className="min-h-10 rounded-lg px-4 text-sm font-medium text-muted hover:bg-paper hover:text-ink"
                        >
                            Cancel
                        </button>
                    </div>
                </div>
            )}
        </Form>
    );
}

/** What someone asked for a person, for whoever may agree to it. */
function Asked({ asked, may }: { asked: Waiting; may: May }) {
    const who = asked.arrived?.name ?? asked.member ?? asked.email;
    return (
        <li
            className={`rounded-xl border bg-white p-4 shadow-sm ${asked.may_approve ? 'border-amber' : 'border-rule'}`}
        >
            <div className="flex flex-wrap items-start gap-3">
                <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-amber/25 text-ink">
                    <Icon name={asked.expired ? 'clock' : 'waiting'} />
                </span>
                <div className="min-w-0 flex-1 basis-56 text-sm">
                    <p className="font-medium break-words">
                        {asked.member && asked.from
                            ? `${who}: from ${roleNames[asked.from].toLowerCase()} to ${roleNames[asked.role].toLowerCase()}`
                            : `${who} as ${aRole(asked.role)}`}
                    </p>
                    {asked.arrived && (
                        <p className="text-muted">
                            {asked.arrived.guest && (
                                <span className="font-medium text-ink">From another company. </span>
                            )}
                            Signed in with {doorNames[asked.arrived.door]} as{' '}
                            <span className="break-all">
                                {account({ login: asked.arrived.login, email: asked.email })}
                            </span>
                            .
                        </p>
                    )}
                    <p className="text-muted">
                        {asked.expired
                            ? 'Nobody agreed in time. Ask again if it still holds.'
                            : asked.yours
                              ? 'You asked. Someone else who approves rules has to agree.'
                              : `${asked.asked_by} asks. ${asked.may_approve ? 'You can agree to it.' : 'Someone else who approves rules has to agree.'}`}
                    </p>
                </div>
                <div className="flex flex-wrap gap-2">
                    {asked.may_approve && (
                        <button
                            type="button"
                            onClick={() => router.post(`/invitations/${asked.id}/approval`)}
                            className="flex min-h-9 items-center gap-1.5 rounded-lg bg-sign px-3.5 text-sm font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name="check" />
                            Agree
                        </button>
                    )}
                    <button
                        type="button"
                        onClick={() => router.delete(`/invitations/${asked.id}`)}
                        className="min-h-9 rounded-lg border border-rule px-3.5 text-sm font-medium hover:border-stop hover:text-stop"
                    >
                        {asked.yours || asked.expired ? 'Take it back' : 'Turn it down'}
                    </button>
                </div>
            </div>
            {asked.may_approve && (
                <div className="mt-3 border-t border-rule pt-3">
                    <Doors may={may} />
                </div>
            )}
        </li>
    );
}

function OpenOne({ open }: { open: Waiting }) {
    return (
        <li className="flex flex-wrap items-center gap-3 rounded-xl border border-rule bg-white p-4 text-sm shadow-sm">
            <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-tint text-sign">
                <Icon name="mail" />
            </span>
            <div className="min-w-0 flex-1 basis-56">
                <p className="font-medium break-words">
                    {open.arrived?.name ?? open.member ?? open.email} as {aRole(open.role)}
                </p>
                <p className="text-muted">
                    {open.expired
                        ? 'It has ended.'
                        : open.arrived
                          ? 'Agreed to. They are in once they enter the code on the page where they wait.'
                          : open.member
                            ? 'Agreed to. They have the role once they enter the code.'
                            : open.wants_link
                              ? 'Agreed to. Nobody made the link yet.'
                              : `The link works until ${day(open.until)}.`}{' '}
                    Asked for by {open.yours ? 'you' : open.asked_by}.
                </p>
                {open.agreed_by && !open.expired && (
                    <ul className="mt-2 flex flex-wrap gap-1.5 text-xs">
                        {!open.member && !open.arrived && (
                            <Chip icon="chain" on={!open.wants_link}>
                                {open.wants_link ? 'The link isn’t made yet' : 'Link sent by whoever is in charge'}
                            </Chip>
                        )}
                        <Chip icon="key" on>
                            {open.may_make_code ? 'You have their code' : `${open.agreed_by} has their code`}
                        </Chip>
                    </ul>
                )}
            </div>
            {open.may_make_code && !open.expired && (
                <button
                    type="button"
                    onClick={() => router.post(`/invitations/${open.id}/code`)}
                    className="flex min-h-9 items-center gap-1.5 rounded-lg border border-rule px-3.5 font-medium hover:border-sign hover:text-sign"
                >
                    <Icon name="key" />
                    New code
                </button>
            )}
            {open.may_share && (
                <button
                    type="button"
                    onClick={() => router.post(`/invitations/${open.id}/link`)}
                    className={`flex min-h-9 items-center gap-1.5 rounded-lg border px-3.5 font-medium ${
                        open.wants_link
                            ? 'border-sign bg-sign text-white hover:bg-sign-deep'
                            : 'border-rule hover:border-sign hover:text-sign'
                    }`}
                >
                    <Icon name="chain" />
                    {open.wants_link ? 'Make the link' : 'New link'}
                </button>
            )}
            <button
                type="button"
                onClick={() => router.delete(`/invitations/${open.id}`)}
                className="min-h-9 rounded-lg border border-rule px-3.5 font-medium hover:border-stop hover:text-stop"
            >
                Take it back
            </button>
        </li>
    );
}

function MemberCard({ member, organization, roles }: { member: Member; organization: Organization; roles: May[] }) {
    const { may_manage: manages, single_sign_on: elsewhere } = organization;
    const [changing, setChanging] = useState<Role | null>(null);
    const [removing, setRemoving] = useState(false);
    const wanted = changing ?? member.role;
    const second = organization.second_person.members[member.role].includes(wanted);
    const several = organization.members.length > 1;
    return (
        <li className="flex flex-col rounded-xl border border-rule bg-white p-4 shadow-sm">
            <div className="flex items-start gap-3">
                <PersonMark id={member.user_id} name={member.name} />
                <div className="min-w-0 flex-1">
                    <p className="truncate font-medium">
                        {member.name}
                        {member.you && <span className="ml-1.5 text-sm font-normal text-muted">you</span>}
                    </p>
                    {member.email && <p className="truncate text-xs text-muted">{member.email}</p>}
                </div>
                {manages && !elsewhere ? (
                    <label className="shrink-0">
                        <span className="sr-only">What {member.name} may do</span>
                        <select
                            value={wanted}
                            onChange={(event) => {
                                const role = event.target.value as Role;
                                setRemoving(false);
                                setChanging(role === member.role ? null : role);
                            }}
                            className="rounded-lg border border-rule bg-white px-2.5 py-1.5 text-sm font-medium focus:border-sign"
                        >
                            {roles.map(({ role }) => (
                                <option key={role} value={role}>
                                    {roleNames[role]}
                                </option>
                            ))}
                        </select>
                    </label>
                ) : (
                    <span className="shrink-0 rounded-full bg-tint px-2.5 py-1 text-xs font-medium text-sign">
                        {roleNames[member.role]}
                    </span>
                )}
            </div>

            {changing ? (
                <div className="mt-3 rounded-lg bg-paper/60 p-3">
                    <p className="mb-3 text-sm">{roleNotes[changing]}</p>
                    <Doors may={roles.find((may) => may.role === changing)!} />
                    {second && (
                        <p className="mt-3 flex items-center gap-2 text-sm">
                            <Icon name="waiting" className="size-4 shrink-0" />
                            Someone else who approves rules has to agree first.
                        </p>
                    )}
                    <div className="mt-3 flex gap-2">
                        <button
                            type="button"
                            onClick={() =>
                                router.put(
                                    `/memberships/${member.id}`,
                                    { role: changing },
                                    { preserveScroll: true, onSuccess: () => setChanging(null) },
                                )
                            }
                            className="flex min-h-9 items-center gap-1.5 rounded-lg bg-sign px-3.5 text-sm font-medium text-white hover:bg-sign-deep"
                        >
                            <Icon name={second ? 'send' : 'check'} />
                            {second ? 'Ask for it' : `Make them ${aRole(changing)}`}
                        </button>
                        <button
                            type="button"
                            onClick={() => setChanging(null)}
                            className="min-h-9 rounded-lg px-3 text-sm text-muted hover:text-ink"
                        >
                            Keep it
                        </button>
                    </div>
                </div>
            ) : (
                <p className="mt-2 text-sm text-muted">{roleNotes[member.role]}</p>
            )}

            <ul className="mt-3 flex flex-wrap gap-1.5 text-xs">
                {(member.single_sign_on || member.two_steps !== null) && (
                    <Chip icon="lock" on={member.two_steps || member.single_sign_on}>
                        {member.single_sign_on
                            ? member.door
                                ? `Signs in with ${doorNames[member.door]}`
                                : 'Signs in at your provider'
                            : member.two_steps
                              ? 'Two-step sign-in'
                              : 'Password only'}
                    </Chip>
                )}
                {manages && (
                    <Chip icon="clock" on>
                        {member.signed_in ? `Here ${ago(member.signed_in)}` : 'No sign-in on record'}
                    </Chip>
                )}
                {organization.limited > 0 && member.limited_projects !== null && (
                    <Chip icon="folder" on={member.limited_projects > 0}>
                        {member.limited_projects === organization.limited
                            ? 'Sees every project'
                            : `Sees ${member.limited_projects} of ${organization.limited} limited projects`}
                    </Chip>
                )}
            </ul>

            {member.you && !member.two_steps && !member.single_sign_on && (
                <Link href="/you" className="mt-3 text-sm font-medium text-sign hover:underline">
                    Add a second step to your sign-in
                </Link>
            )}

            {member.tokens.length > 0 && <Tokens tokens={member.tokens} />}

            {manages && several && (
                <div className="mt-auto pt-3">
                    {removing ? (
                        <div className="flex flex-wrap items-center gap-2 rounded-lg bg-stop/5 p-3 text-sm">
                            <p className="min-w-0 flex-1 basis-48">
                                {member.you ? 'You' : member.name} can&apos;t get in from this moment, and{' '}
                                {member.you ? 'your' : 'their'} tokens stop. What {member.you ? 'you' : 'they'} did
                                stays on record.
                            </p>
                            <button
                                type="button"
                                onClick={() => router.delete(`/memberships/${member.id}`, { preserveScroll: true })}
                                className="min-h-9 rounded-lg bg-stop px-3.5 font-medium text-white hover:opacity-90"
                            >
                                {member.you ? 'Leave' : 'Remove them'}
                            </button>
                            <button
                                type="button"
                                onClick={() => setRemoving(false)}
                                className="min-h-9 rounded-lg px-3 text-muted hover:text-ink"
                            >
                                Keep
                            </button>
                        </div>
                    ) : (
                        <button
                            type="button"
                            onClick={() => {
                                setChanging(null);
                                setRemoving(true);
                            }}
                            className="text-sm text-stop hover:underline"
                        >
                            {member.you ? `Leave ${organization.name}` : 'Remove'}
                        </button>
                    )}
                </div>
            )}
        </li>
    );
}

function Chip({ icon, on, children }: { icon: IconName; on: boolean; children: ReactNode }) {
    return (
        <li
            className={`flex items-center gap-1 rounded-full px-2 py-0.5 ${on ? 'bg-tint text-ink' : 'border border-dashed border-rule text-muted'}`}
        >
            <Icon name={icon} className="size-3" />
            {children}
        </li>
    );
}

/** A member's API tokens, which whoever is in charge can cancel. */
function Tokens({ tokens }: { tokens: Token[] }) {
    return (
        <details className="mt-3 text-sm">
            <summary className="cursor-pointer text-sign">
                {tokens.length === 1 ? '1 API token' : `${tokens.length} API tokens`}
            </summary>
            <ul className="mt-2 divide-y divide-rule rounded-lg border border-rule">
                {tokens.map((token) => (
                    <li key={token.id} className="flex items-center gap-2 px-3 py-2">
                        <Icon name="key" className="size-3.5 shrink-0 text-muted" />
                        <span className="min-w-0 flex-1 truncate">{token.name}</span>
                        <span className="shrink-0 text-xs text-muted">
                            {token.expires_at ? `until ${day(token.expires_at)}` : 'ended'}
                        </span>
                        <button
                            type="button"
                            onClick={() => router.delete(`/api-tokens/${token.id}`, { preserveScroll: true })}
                            className="shrink-0 text-xs text-stop hover:underline"
                        >
                            Cancel
                        </button>
                    </li>
                ))}
            </ul>
        </details>
    );
}
