import { router, useForm, usePage } from '@inertiajs/react';

import Layout from '../../components/Layout';
import { type EventKey, eventShort } from '../../components/events';
import { Icon } from '../../components/icons';
import type { OnePress } from '../../components/integrations/services';
import AddChannel, { type OrganizationInfo } from '../../components/notifications/AddChannel';
import AddressTile from '../../components/notifications/AddressTile';
import { type EventInfo, eventIcon, type Kind, kinds, ServiceMark } from '../../components/notifications/kinds';
import { savedOnTheWay, useSlack } from '../../components/notifications/slack';
import type { SharedProps } from '../../types';

type Medium = 'email' | 'slack' | 'teams';

interface Settings {
    choices: Record<Medium, EventKey[]>;
    /** The channel's name, or its address's host and last characters. Never the address. */
    slack: string | null;
    teams: string | null;
}

/** Where a channel is chosen at the service, instead of pasting its address. */
interface OnePresses {
    slack: OnePress | null;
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

/** A segment for each event, filled where something reaches you. */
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

/** What someone chose, as it is on the page. */
const useChoices = ({ choices }: Settings) =>
    useForm({
        email: choices.email,
        slack: choices.slack,
        teams: choices.teams,
        slack_webhook: '',
        teams_webhook: '',
        forget_slack: false,
        forget_teams: false,
    });

function YourChoices({
    events,
    settings,
    form,
    onePress,
    saveFirst,
}: {
    events: EventInfo[];
    settings: Settings;
    form: ReturnType<typeof useChoices>;
    onePress: OnePresses;
    saveFirst: () => Promise<void>;
}) {
    const { auth } = usePage<SharedProps>().props;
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
    const slack = useSlack(saveFirst);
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
        <section className="mb-8 rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5">
            <div className="mb-5 flex flex-wrap items-start justify-between gap-4">
                <div>
                    <h2 className="font-semibold">What reaches you</h2>
                    <p className="text-sm text-muted">
                        You only hear about what you can act on, and where you want to.
                    </p>
                </div>
                <Coverage events={events} reached={(key) => media.some((medium) => on(medium.key, key))} />
            </div>

            <div className="mb-6 grid gap-3 md:grid-cols-3">
                <div className="flex min-w-0 flex-col rounded-xl border border-good p-4 ring-1 ring-good/50">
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
                    error={form.errors.slack_webhook ?? slack.error}
                    onValue={(value) => form.setData('slack_webhook', value)}
                    onForget={(forget) => form.setData('forget_slack', forget)}
                    onePress={onePress.slack}
                    connect={() => void slack.choose()}
                    busy={slack.busy || form.processing}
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
                                    <span title={reachable[medium.key] ? undefined : `Connect ${medium.name} first`}>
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
        </section>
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

function SharedChannels({
    events,
    organizations,
    channels,
    onePress,
    saveFirst,
}: {
    events: EventInfo[];
    organizations: OrganizationInfo[];
    channels: Channel[];
    onePress: OnePresses;
    saveFirst: () => Promise<void>;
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
                            className="flex min-w-0 flex-col rounded-xl border border-rule bg-white p-4 shadow-sm"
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
            {canManage && (
                <AddChannel
                    events={events}
                    organizations={organizations}
                    onePress={onePress.slack}
                    saveFirst={saveFirst}
                />
            )}
        </div>
    );
}

export default function Index({
    events,
    settings,
    organizations,
    channels,
    one_press,
}: {
    events: EventInfo[];
    settings: Settings;
    organizations: OrganizationInfo[];
    channels: Channel[];
    canManage: boolean;
    one_press: OnePresses;
}) {
    const form = useChoices(settings);
    const saveFirst = () =>
        new Promise<void>((goOn, stop) => {
            if (!form.isDirty) {
                goOn();
                return;
            }
            let saved = false;
            router.put('/notification-settings', savedOnTheWay(form.data), {
                preserveScroll: true,
                onSuccess: () => {
                    saved = true;
                },
                onError: (errors) => form.setError(errors),
                onFinish: () =>
                    saved ? goOn() : stop(new Error('What you changed above isn’t saved yet. Check it first.')),
            });
        });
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
            <YourChoices events={events} settings={settings} form={form} onePress={one_press} saveFirst={saveFirst} />
            <SharedChannels
                events={events.filter((event) => !event.private)}
                organizations={organizations}
                channels={channels}
                onePress={one_press}
                saveFirst={saveFirst}
            />
        </Layout>
    );
}
