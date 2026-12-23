import { router, useForm, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import Layout from '../../components/Layout';
import { copyText } from '../../components/copy';
import { type EventKey, eventShort } from '../../components/events';
import DraftNote from '../../components/helper/DraftNote';
import { draftSent, useDraft } from '../../components/helper/store';
import { Icon, type IconName } from '../../components/icons';
import { Logo } from '../../components/logos';
import { Dot } from '../../components/overview';
import type { SharedProps } from '../../types';

type Medium = 'email' | 'slack' | 'teams';
type Kind = 'slack' | 'teams' | 'webhook';

interface EventInfo {
    key: EventKey;
    label: string;
    detail: string;
    /** About their own plan, so no shared channel hears it. */
    private: boolean;
}

interface Settings {
    choices: Record<Medium, EventKey[]>;
    /** The saved address's host and last characters, never the address. */
    slack: string | null;
    teams: string | null;
}

interface OrganizationInfo {
    id: number;
    name: string;
    canManage: boolean;
    teams: string[];
}

interface Channel {
    id: number;
    organization_id: number;
    organization: string;
    kind: Kind;
    name: string;
    team: string | null;
    events: EventKey[];
    hint: string | null;
    canManage: boolean;
}

const eventIcon: Record<EventKey, IconName> = {
    'run.awaiting_approval': 'waiting',
    'run.waiting_for_person': 'terminal',
    'rule_version.awaiting_approval': 'rules',
    'proposal.waiting': 'proposals',
    'run.failed': 'warning',
    'run.blocked': 'blocked',
    'plan.limit_reached': 'gauge',
    'plan.limit_reset': 'waiting',
};

const kinds: Record<Kind, { name: string; placeholder: string; help: string }> = {
    slack: {
        name: 'Slack',
        placeholder: 'https://hooks.slack.com/services/…',
        help: 'In Slack, add the Incoming Webhooks app and pick the channel, or “Privately to you”.',
    },
    teams: {
        name: 'Microsoft Teams',
        placeholder: 'https://…webhook.office.com/… or a workflow address',
        help: 'In Teams, use the workflow “Post to a channel when a webhook request is received”, and paste its address.',
    },
    webhook: {
        name: 'Webhook',
        placeholder: 'https://example.com/tollgate',
        help: 'Tollgate sends each event as JSON, signed with the secret below.',
    },
};

const inputClass = 'w-full rounded-md border border-rule bg-white px-3 py-2 text-sm';

function ServiceMark({ kind, size = 'size-10' }: { kind: Kind | 'email'; size?: string }) {
    if (kind === 'slack' || kind === 'teams') {
        return <Logo service={kind} name={kinds[kind].name} size={size} />;
    }
    return (
        <span
            className={`flex shrink-0 items-center justify-center rounded-lg border border-rule bg-tint text-sign ${size}`}
        >
            <Icon name={kind === 'email' ? 'mail' : 'webhook'} className="size-5" />
        </span>
    );
}

function Switch({
    on,
    disabled = false,
    label,
    onChange,
}: {
    on: boolean;
    disabled?: boolean;
    label: string;
    onChange: (on: boolean) => void;
}) {
    return (
        <button
            type="button"
            role="switch"
            aria-checked={on}
            aria-label={label}
            disabled={disabled}
            onClick={() => onChange(!on)}
            className={`relative inline-flex h-5 w-9 shrink-0 sm:h-6 sm:w-11 items-center rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sign disabled:cursor-not-allowed disabled:opacity-40 ${
                on ? 'bg-sign' : 'bg-rule'
            }`}
        >
            <span
                className={`inline-block size-4 rounded-full bg-white shadow transition-transform sm:size-5 ${on ? 'translate-x-4.5 sm:translate-x-5.5' : 'translate-x-0.5'}`}
            />
        </button>
    );
}

function Card({ children, className = '' }: { children: ReactNode; className?: string }) {
    return (
        <section className={`rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5 ${className}`}>
            {children}
        </section>
    );
}

/** Five segments, one per event, filled where something reaches you. */
function Coverage({ events, reached }: { events: EventInfo[]; reached: (key: EventKey) => boolean }) {
    const count = events.filter((event) => reached(event.key)).length;
    return (
        <div className="min-w-48">
            <p className="mb-1 text-sm">
                <span className="font-semibold">{count}</span> of {events.length} events reach you
            </p>
            <div className="flex gap-0.5" aria-hidden="true">
                {events.map((event) => (
                    <span
                        key={event.key}
                        title={event.label}
                        className={`h-2 flex-1 rounded-sm first:rounded-l-full last:rounded-r-full ${reached(event.key) ? 'bg-sign' : 'bg-rule'}`}
                    />
                ))}
            </div>
        </div>
    );
}

function AddressTile({
    medium,
    saved,
    value,
    forget,
    error,
    onValue,
    onForget,
}: {
    medium: 'slack' | 'teams';
    saved: string | null;
    value: string;
    forget: boolean;
    error?: string;
    onValue: (value: string) => void;
    onForget: (forget: boolean) => void;
}) {
    const [replacing, setReplacing] = useState(false);
    const connected = saved !== null && !forget;
    return (
        <div
            className={`flex flex-col rounded-xl border p-4 ${connected ? 'border-good ring-1 ring-good/50' : 'border-rule'}`}
        >
            <div className="flex items-center gap-3">
                <ServiceMark kind={medium} />
                <div className="min-w-0">
                    <p className="font-medium">{kinds[medium].name}</p>
                    <p className={`flex items-center gap-1.5 text-xs ${connected ? 'text-sign' : 'text-muted'}`}>
                        {connected ? (
                            <Icon name="connected" className="size-3.5" />
                        ) : (
                            <Dot color="bg-rule" size="size-2" />
                        )}
                        {connected ? 'Connected' : forget ? 'Removed when you save' : 'Not connected'}
                    </p>
                </div>
            </div>
            {connected && <p className="mt-2 truncate font-mono text-xs text-muted">{saved}</p>}
            {(!connected || replacing) && !forget && (
                <div className="mt-3">
                    <label className="sr-only" htmlFor={`${medium}_webhook`}>
                        Your {kinds[medium].name} incoming webhook
                    </label>
                    <input
                        id={`${medium}_webhook`}
                        type="password"
                        autoComplete="off"
                        value={value}
                        onChange={(event) => onValue(event.target.value)}
                        placeholder={kinds[medium].placeholder}
                        className={`${inputClass} font-mono`}
                    />
                    <p className="mt-1 text-xs text-muted">{kinds[medium].help}</p>
                </div>
            )}
            {error && <p className="mt-1 text-xs text-stop">{error}</p>}
            {saved !== null && (
                <div className="mt-auto flex gap-3 pt-3 text-xs">
                    {!forget && (
                        <button
                            type="button"
                            className="text-sign hover:underline"
                            onClick={() => setReplacing(!replacing)}
                        >
                            {replacing ? 'Keep the saved one' : 'Replace'}
                        </button>
                    )}
                    <button
                        type="button"
                        className="text-muted hover:text-stop hover:underline"
                        onClick={() => onForget(!forget)}
                    >
                        {forget ? 'Keep it' : 'Remove'}
                    </button>
                </div>
            )}
        </div>
    );
}

function YourChoices({ events, settings }: { events: EventInfo[]; settings: Settings }) {
    const { auth } = usePage<SharedProps>().props;
    const form = useForm({
        email: settings.choices.email,
        slack: settings.choices.slack,
        teams: settings.choices.teams,
        slack_webhook: '',
        teams_webhook: '',
        forget_slack: false,
        forget_teams: false,
    });
    const reachable: Record<Medium, boolean> = {
        email: true,
        slack: (settings.slack !== null && !form.data.forget_slack) || form.data.slack_webhook.trim() !== '',
        teams: (settings.teams !== null && !form.data.forget_teams) || form.data.teams_webhook.trim() !== '',
    };
    const on = (medium: Medium, key: EventKey) => reachable[medium] && form.data[medium].includes(key);
    const toggle = (medium: Medium, key: EventKey, value: boolean) =>
        form.setData(
            medium,
            value ? [...form.data[medium], key] : form.data[medium].filter((chosen: EventKey) => chosen !== key),
        );
    const save = () =>
        form.put('/notification-settings', {
            preserveScroll: true,
            onSuccess: () =>
                form.setData((data) => ({
                    ...data,
                    slack_webhook: '',
                    teams_webhook: '',
                    forget_slack: false,
                    forget_teams: false,
                })),
        });
    const media: { key: Medium; name: string }[] = [
        { key: 'email', name: 'Email' },
        { key: 'slack', name: 'Slack' },
        { key: 'teams', name: 'Teams' },
    ];

    return (
        <Card className="mb-8">
            <div className="mb-5 flex flex-wrap items-start justify-between gap-4">
                <div>
                    <h2 className="font-semibold">What reaches you</h2>
                    <p className="text-sm text-muted">
                        You only hear about what you can act on. Slack and Teams go to a webhook of your own.
                    </p>
                </div>
                <Coverage events={events} reached={(key) => media.some((medium) => on(medium.key, key))} />
            </div>

            <div className="mb-6 grid gap-3 md:grid-cols-3">
                <div className="flex flex-col rounded-xl border border-good p-4 ring-1 ring-good/50">
                    <div className="flex items-center gap-3">
                        <ServiceMark kind="email" />
                        <div className="min-w-0">
                            <p className="font-medium">Email</p>
                            <p className="flex items-center gap-1.5 text-xs text-sign">
                                <Icon name="connected" className="size-3.5" />
                                Always on hand
                            </p>
                        </div>
                    </div>
                    <p className="mt-2 truncate text-xs text-muted">
                        To {auth.user?.email ?? 'your account’s address'}
                    </p>
                </div>
                <AddressTile
                    medium="slack"
                    saved={settings.slack}
                    value={form.data.slack_webhook}
                    forget={form.data.forget_slack}
                    error={form.errors.slack_webhook}
                    onValue={(value) => form.setData('slack_webhook', value)}
                    onForget={(forget) => form.setData('forget_slack', forget)}
                />
                <AddressTile
                    medium="teams"
                    saved={settings.teams}
                    value={form.data.teams_webhook}
                    forget={form.data.forget_teams}
                    error={form.errors.teams_webhook}
                    onValue={(value) => form.setData('teams_webhook', value)}
                    onForget={(forget) => form.setData('forget_teams', forget)}
                />
            </div>

            <table className="w-full text-sm">
                <thead>
                    <tr className="border-b border-rule text-left text-xs text-muted">
                        <th className="py-2 pr-3 font-medium">Event</th>
                        {media.map((medium) => (
                            <th key={medium.key} className="w-12 px-0.5 py-2 text-center font-medium sm:w-24 sm:px-1">
                                {medium.name}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {events.map((event) => (
                        <tr key={event.key} className="border-b border-rule/60 last:border-0">
                            <td className="py-3 pr-3">
                                <div className="flex items-start gap-3">
                                    <span className="mt-0.5 hidden size-8 shrink-0 sm:flex items-center justify-center rounded-lg bg-tint text-sign">
                                        <Icon name={eventIcon[event.key]} />
                                    </span>
                                    <div>
                                        <p className="font-medium">{event.label}</p>
                                        <p className="text-xs text-muted">{event.detail}</p>
                                    </div>
                                </div>
                            </td>
                            {media.map((medium) => (
                                <td key={medium.key} className="px-0.5 py-3 text-center sm:px-1">
                                    <span
                                        title={
                                            reachable[medium.key] ? undefined : `Add your ${medium.name} webhook first`
                                        }
                                    >
                                        <Switch
                                            on={on(medium.key, event.key)}
                                            disabled={!reachable[medium.key]}
                                            label={`${event.label} by ${medium.name}`}
                                            onChange={(value) => toggle(medium.key, event.key, value)}
                                        />
                                    </span>
                                </td>
                            ))}
                        </tr>
                    ))}
                </tbody>
            </table>

            <div className="mt-5 flex flex-wrap items-center gap-3">
                <button
                    type="button"
                    onClick={save}
                    disabled={form.processing}
                    className="rounded-md bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                >
                    Save what reaches me
                </button>
                {form.recentlySuccessful && (
                    <span className="flex items-center gap-1 text-sm text-sign">
                        <Icon name="check" className="size-4" /> Saved
                    </span>
                )}
                <p className="text-xs text-muted">
                    Nothing can be approved from a message. Approving still needs the run’s code, here.
                </p>
            </div>
        </Card>
    );
}

function EventChips({ events, chosen }: { events: EventInfo[]; chosen: EventKey[] }) {
    return (
        <ul className="flex flex-wrap gap-1" aria-label="Events it hears about">
            {events.map((event) => {
                const on = chosen.includes(event.key);
                return (
                    <li
                        key={event.key}
                        className={`flex items-center gap-1 rounded-full px-2 py-0.5 text-xs ${
                            on
                                ? 'bg-tint text-sign'
                                : 'border border-dashed border-rule text-muted line-through decoration-muted/50'
                        }`}
                    >
                        <Icon name={eventIcon[event.key]} className="size-3" />
                        {eventShort[event.key]}
                        <span className="sr-only">{on ? '(on)' : '(off)'}</span>
                    </li>
                );
            })}
        </ul>
    );
}

function newSecret(): string {
    const bytes = new Uint8Array(24);
    crypto.getRandomValues(bytes);
    return `tgwh_${Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')}`;
}

function AddChannel({ events, organizations }: { events: EventInfo[]; organizations: OrganizationInfo[] }) {
    const managed = organizations.filter((organization) => organization.canManage);
    const draft = useDraft('channel');
    const asked = draft?.fields.events;
    const form = useForm({
        organization_id: draft?.organization_id ?? managed[0]?.id ?? 0,
        kind: (draft?.fields.kind ?? 'slack') as Kind,
        name: draft?.fields.name ?? '',
        team: draft?.fields.team ?? '',
        url: '',
        secret: newSecret(),
        events: events.map((event) => event.key).filter((key) => asked?.includes(key) ?? true),
    });
    const [copied, setCopied] = useState(false);
    const organization = managed.find((candidate) => candidate.id === Number(form.data.organization_id));
    const submit = () =>
        form.post('/notification-channels', {
            preserveScroll: true,
            onSuccess: () => {
                draftSent();
                form.reset();
                form.setData('secret', newSecret());
                setCopied(false);
            },
        });
    const copy = async () => {
        setCopied(await copyText(form.data.secret));
    };

    return (
        <Card>
            {draft && <DraftNote next="Paste the channel's address, then press Add channel." />}
            <h3 className="mb-1 font-semibold">Add a shared channel</h3>
            <p className="mb-4 text-sm text-muted">The address is encrypted and never shown again.</p>
            <div className="mb-4 grid gap-2 sm:grid-cols-3" role="radiogroup" aria-label="Kind">
                {(Object.keys(kinds) as Kind[]).map((kind) => (
                    <button
                        key={kind}
                        type="button"
                        role="radio"
                        aria-checked={form.data.kind === kind}
                        onClick={() => form.setData('kind', kind)}
                        className={`flex items-center gap-3 rounded-xl border p-3 text-left ${
                            form.data.kind === kind
                                ? 'border-sign bg-tint ring-1 ring-sign'
                                : 'border-rule hover:bg-paper'
                        }`}
                    >
                        <ServiceMark kind={kind} size="size-9" />
                        <span className="text-sm font-medium">{kinds[kind].name}</span>
                    </button>
                ))}
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
                {managed.length > 1 && (
                    <div>
                        <label className="mb-1 block text-sm" htmlFor="channel_organization">
                            Organization
                        </label>
                        <select
                            id="channel_organization"
                            value={form.data.organization_id}
                            onChange={(event) => form.setData('organization_id', Number(event.target.value))}
                            className={inputClass}
                        >
                            {managed.map((candidate) => (
                                <option key={candidate.id} value={candidate.id}>
                                    {candidate.name}
                                </option>
                            ))}
                        </select>
                    </div>
                )}
                <div>
                    <label className="mb-1 block text-sm" htmlFor="channel_name">
                        Name
                    </label>
                    <input
                        id="channel_name"
                        value={form.data.name}
                        onChange={(event) => form.setData('name', event.target.value)}
                        placeholder={form.data.kind === 'webhook' ? 'Audit log' : '#code-review'}
                        className={inputClass}
                    />
                    {form.errors.name && <p className="mt-1 text-xs text-stop">{form.errors.name}</p>}
                </div>
                <div>
                    <label className="mb-1 block text-sm" htmlFor="channel_team">
                        Hears about
                    </label>
                    <select
                        id="channel_team"
                        value={form.data.team}
                        onChange={(event) => form.setData('team', event.target.value)}
                        className={inputClass}
                    >
                        <option value="">The whole organization</option>
                        {organization?.teams.map((team) => (
                            <option key={team} value={team}>
                                Team {team} only
                            </option>
                        ))}
                    </select>
                </div>
            </div>
            <div className="mt-3">
                <label className="mb-1 block text-sm" htmlFor="channel_url">
                    Address
                </label>
                <input
                    id="channel_url"
                    type="password"
                    autoComplete="off"
                    value={form.data.url}
                    onChange={(event) => form.setData('url', event.target.value)}
                    placeholder={kinds[form.data.kind].placeholder}
                    className={`${inputClass} font-mono`}
                />
                <p className="mt-1 text-xs text-muted">{kinds[form.data.kind].help}</p>
                {form.errors.url && <p className="mt-1 text-xs text-stop">{form.errors.url}</p>}
            </div>
            {form.data.kind === 'webhook' && (
                <div className="mt-3 rounded-lg border border-amber/60 bg-amber/10 p-3">
                    <label className="mb-1 block text-sm font-medium" htmlFor="channel_secret">
                        Signing secret
                    </label>
                    <div className="flex gap-2">
                        <input
                            id="channel_secret"
                            readOnly
                            value={form.data.secret}
                            className={`${inputClass} font-mono text-xs`}
                        />
                        <button
                            type="button"
                            onClick={copy}
                            className="flex shrink-0 items-center gap-1 rounded-md border border-rule bg-white px-3 text-sm hover:bg-paper"
                        >
                            <Icon name={copied ? 'check' : 'copy'} className="size-4" />
                            {copied ? 'Copied' : 'Copy'}
                        </button>
                        <button
                            type="button"
                            onClick={() => {
                                form.setData('secret', newSecret());
                                setCopied(false);
                            }}
                            className="shrink-0 rounded-md border border-rule bg-white px-3 text-sm hover:bg-paper"
                        >
                            New
                        </button>
                    </div>
                    <p className="mt-1 text-xs text-muted">
                        Copy it now: Tollgate never shows it again. Each request carries{' '}
                        <code className="font-mono">Tollgate-Signature: t=…,v1=…</code>, the HMAC-SHA256 of the time, a
                        dot and the body.
                    </p>
                    {form.errors.secret && <p className="mt-1 text-xs text-stop">{form.errors.secret}</p>}
                </div>
            )}
            <fieldset className="mt-4">
                <legend className="mb-2 text-sm">Events</legend>
                <div className="flex flex-wrap gap-2">
                    {events.map((event) => {
                        const on = form.data.events.includes(event.key);
                        return (
                            <button
                                key={event.key}
                                type="button"
                                aria-pressed={on}
                                onClick={() =>
                                    form.setData(
                                        'events',
                                        on
                                            ? form.data.events.filter((chosen: EventKey) => chosen !== event.key)
                                            : [...form.data.events, event.key],
                                    )
                                }
                                className={`flex items-center gap-1.5 rounded-full border px-3 py-1 text-sm ${
                                    on
                                        ? 'border-sign bg-sign text-white'
                                        : 'border-rule bg-white text-muted hover:bg-paper'
                                }`}
                            >
                                <Icon name={on ? 'check' : eventIcon[event.key]} className="size-3.5" />
                                {eventShort[event.key]}
                            </button>
                        );
                    })}
                </div>
                {form.errors.events && <p className="mt-1 text-xs text-stop">{form.errors.events}</p>}
            </fieldset>
            <button
                type="button"
                onClick={submit}
                disabled={form.processing}
                className="mt-5 flex items-center gap-1.5 rounded-md bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
            >
                <Icon name="plus" className="size-4" />
                Add channel
            </button>
        </Card>
    );
}

function SharedChannels({
    events,
    organizations,
    channels,
}: {
    events: EventInfo[];
    organizations: OrganizationInfo[];
    channels: Channel[];
}) {
    const remove = (channel: Channel) => {
        if (window.confirm(`Remove ${channel.name}? It will hear about nothing more.`)) {
            router.delete(`/notification-channels/${channel.id}`, { preserveScroll: true });
        }
    };
    const canManage = organizations.some((organization) => organization.canManage);
    return (
        <div>
            <div className="mb-3">
                <h2 className="font-semibold">Shared channels</h2>
                <p className="text-sm text-muted">
                    Slack and Teams channels for a whole organization or one team, and signed webhooks to other systems.
                    Everyone sees where messages go; chief engineers add and remove them.
                </p>
            </div>
            {channels.length === 0 ? (
                <p className="mb-6 rounded-xl border border-dashed border-rule bg-white/60 p-6 text-center text-sm text-muted">
                    No shared channels yet{canManage ? '. Add one below.' : '.'}
                </p>
            ) : (
                <ul className="mb-6 grid gap-3 md:grid-cols-2">
                    {channels.map((channel) => (
                        <li
                            key={channel.id}
                            className="flex flex-col rounded-xl border border-rule bg-white p-4 shadow-sm"
                        >
                            <div className="flex items-start gap-3">
                                <ServiceMark kind={channel.kind} />
                                <div className="min-w-0 flex-1">
                                    <p className="truncate font-medium">{channel.name}</p>
                                    <p className="flex flex-wrap items-center gap-1.5 text-xs text-muted">
                                        <span>{kinds[channel.kind].name}</span>
                                        <span aria-hidden="true">·</span>
                                        <span className="flex items-center gap-1">
                                            <Icon name="people" className="size-3" />
                                            {channel.team ? `Team ${channel.team}` : 'Whole organization'}
                                        </span>
                                        {organizations.length > 1 && (
                                            <>
                                                <span aria-hidden="true">·</span>
                                                <span>{channel.organization}</span>
                                            </>
                                        )}
                                    </p>
                                    {channel.hint && (
                                        <p className="mt-1 truncate font-mono text-xs text-muted">{channel.hint}</p>
                                    )}
                                </div>
                                {channel.canManage && (
                                    <button
                                        type="button"
                                        onClick={() => remove(channel)}
                                        className="rounded-md p-1.5 text-muted hover:bg-paper hover:text-stop"
                                        aria-label={`Remove ${channel.name}`}
                                    >
                                        <Icon name="trash" className="size-4" />
                                    </button>
                                )}
                            </div>
                            <div className="mt-3">
                                <EventChips events={events} chosen={channel.events} />
                            </div>
                        </li>
                    ))}
                </ul>
            )}
            {canManage && <AddChannel events={events} organizations={organizations} />}
        </div>
    );
}

export default function Index({
    events,
    settings,
    organizations,
    channels,
}: {
    events: EventInfo[];
    settings: Settings;
    organizations: OrganizationInfo[];
    channels: Channel[];
    canManage: boolean;
}) {
    return (
        <Layout title="Notifications">
            <h1 className="mb-2 flex items-center gap-2 text-2xl font-semibold">
                <Icon name="notifications" className="size-6 text-sign" />
                Notifications
            </h1>
            <p className="mb-6 max-w-2xl text-sm text-muted">
                Tollgate tells the people who can act, as soon as there is something to act on. A message carries the
                title, the project, the risk and what is still needed, with a link here. Never the patch, the task or
                hidden text.
            </p>
            <YourChoices events={events} settings={settings} />
            <SharedChannels
                events={events.filter((event) => !event.private)}
                organizations={organizations}
                channels={channels}
            />
        </Layout>
    );
}
