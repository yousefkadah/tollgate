import { useForm } from '@inertiajs/react';
import { useState } from 'react';

import { copyText } from '../copy';
import { type EventKey, eventShort } from '../events';
import DraftNote from '../helper/DraftNote';
import { draftSent, useDraft } from '../helper/store';
import { Icon } from '../icons';
import type { OnePress } from '../integrations/services';
import { type EventInfo, eventIcon, inputClass, type Kind, kinds, ServiceMark } from './kinds';
import { Relayed, useSlack } from './slack';

export interface OrganizationInfo {
    id: number;
    name: string;
    canManage: boolean;
    teams: string[];
}

function newSecret(): string {
    const bytes = new Uint8Array(24);
    crypto.getRandomValues(bytes);
    return `tgwh_${Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')}`;
}

/** Shares a channel, or another system, with an organization or one of its teams. */
export default function AddChannel({
    events,
    organizations,
    onePress,
    saveFirst,
}: {
    events: EventInfo[];
    organizations: OrganizationInfo[];
    /** Set where a channel is chosen at Slack, instead of pasting its address. */
    onePress: OnePress | null;
    /** Saves what was changed elsewhere on the page, before it is left for Slack. */
    saveFirst: () => Promise<void>;
}) {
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
    const [pasting, setPasting] = useState(false);
    const slack = useSlack(saveFirst);
    const chooses = form.data.kind === 'slack' && onePress !== null && !pasting;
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
    const choose = () => {
        const { organization_id, name, team, events: chosen } = form.data;
        void slack.choose({ organization_id, name, team, events: chosen });
    };
    const copy = async () => {
        setCopied(await copyText(form.data.secret));
    };

    return (
        <section className="rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5">
            {draft && (
                <DraftNote
                    next={
                        chooses
                            ? 'Check it, then press Continue on Slack and choose the channel there.'
                            : 'Paste the channel’s address, then press Add channel.'
                    }
                />
            )}
            <h3 className="mb-1 font-semibold">Add a shared channel</h3>
            <p className="mb-4 text-sm text-muted">
                {chooses
                    ? 'You choose the channel at Slack, and come back here with it added.'
                    : 'The address is encrypted and never shown again.'}
            </p>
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
                    {chooses && <p className="mt-1 text-xs text-muted">Left empty, it gets the channel’s own name.</p>}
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
            {!chooses && (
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
            )}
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
            {chooses && slack.error && (
                <p role="alert" className="mt-4 text-sm text-stop">
                    {slack.error}
                </p>
            )}
            <div className="mt-5 flex flex-wrap items-center gap-x-5 gap-y-3">
                <button
                    type="button"
                    onClick={chooses ? choose : submit}
                    disabled={form.processing || slack.busy}
                    className="flex items-center gap-1.5 rounded-md bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                >
                    {!chooses && <Icon name="plus" className="size-4" />}
                    {chooses ? (slack.busy ? 'Opening Slack…' : 'Continue on Slack') : 'Add channel'}
                    {chooses && !slack.busy && <Icon name="arrow" className="size-4" />}
                </button>
                {form.data.kind === 'slack' && onePress !== null && (
                    <button
                        type="button"
                        onClick={() => setPasting(!pasting)}
                        className="text-sm text-muted hover:text-sign hover:underline"
                    >
                        {pasting ? 'Choose it at Slack instead' : 'Paste an address instead'}
                    </button>
                )}
            </div>
            {chooses && onePress && (
                <p className="mt-3 max-w-xl text-xs text-muted">
                    <Relayed onePress={onePress} />
                </p>
            )}
        </section>
    );
}
