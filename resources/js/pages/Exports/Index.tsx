import { router, useForm } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { type BackupsState, Backups } from '../../components/exports/Backups';
import Layout from '../../components/Layout';
import { copyText } from '../../components/copy';
import { Icon, type IconName } from '../../components/icons';
import { Logo } from '../../components/logos';
import { Dot } from '../../components/overview';
import { ago } from '../../components/progress';

type Kind = 'splunk' | 'datadog' | 'elastic' | 'webhook' | 's3';
type Lock = 'governance' | 'compliance';

interface Destination {
    id: number;
    kind: Kind;
    name: string;
    endpoint: string;
    settings: {
        index: string | null;
        region: string | null;
        bucket: string | null;
        prefix: string | null;
        /** The last four characters only. */
        access_key_id: string | null;
        object_lock: Lock | null;
    };
    exported: number;
    pending: number;
    oldest_pending_at: string | null;
    failures: number;
    last_error: string | null;
    last_attempt_at: string | null;
    last_success_at: string | null;
    next_attempt_at: string | null;
    created_at: string;
}

interface OrganizationExports {
    organization: { id: number; name: string };
    retentionDays: number | null;
    canManage: boolean;
    destinations: Destination[];
    journal: { events: number; verified: boolean; head: string | null };
}

interface KindInfo {
    name: string;
    what: string;
    endpoint: string;
    credential: string | null;
    help: string;
}

const kinds: Record<Kind, KindInfo> = {
    splunk: {
        name: 'Splunk',
        what: 'HTTP Event Collector',
        endpoint: 'https://splunk.example.com:8088/services/collector/event',
        credential: 'HEC token',
        help: 'The collector’s event endpoint. Each record is one event, with source tollgate.',
    },
    datadog: {
        name: 'Datadog',
        what: 'Log intake',
        endpoint: 'https://http-intake.logs.datadoghq.com/api/v2/logs',
        credential: 'API key',
        help: 'Your site’s log intake, such as http-intake.logs.datadoghq.eu for the EU.',
    },
    elastic: {
        name: 'Elastic',
        what: 'Bulk API',
        endpoint: 'https://my-deployment.es.eu-west-1.aws.elastic.cloud',
        credential: 'API key',
        help: 'The Elasticsearch address. Records are created with their key as the ID, so a repeat is dropped.',
    },
    webhook: {
        name: 'Any endpoint',
        what: 'Signed JSON',
        endpoint: 'https://audit.example.com/tollgate',
        credential: null,
        help: 'Receives {"delivery", "records": [...]} as JSON.',
    },
    s3: {
        name: 'S3 bucket',
        what: 'S3-compatible',
        endpoint: 'https://s3.eu-west-1.amazonaws.com',
        credential: 'Secret access key',
        help: 'The S3 endpoint alone. Amazon S3, MinIO, Cloudflare R2 and others that speak S3 work.',
    },
};

const kindOrder: Kind[] = ['splunk', 'datadog', 'elastic', 'webhook', 's3'];

const inputClass = 'w-full rounded-md border border-rule bg-white px-3 py-2 text-sm';

export default function ExportsIndex({
    organizations,
    backups,
}: {
    organizations: OrganizationExports[];
    backups: BackupsState | null;
}) {
    return (
        <Layout title="Exports">
            <div className="mb-6">
                <h1 className="text-2xl font-semibold tracking-tight">Exports</h1>
                <p className="mt-1 max-w-2xl text-sm text-muted">
                    Send Tollgate’s record to where your compliance team keeps everything else. Each event leaves with
                    its hash, so whoever receives it can check nothing was changed, removed or reordered.
                </p>
            </div>
            <WhatLeaves />
            {organizations.length === 0 ? (
                <div className="mt-6 rounded-xl border border-dashed border-rule bg-white/60 p-8 text-center text-sm text-muted">
                    Exports are for chief engineers, rule approvers and auditors.
                </div>
            ) : (
                organizations.map((entry) => (
                    <OrganizationSection key={entry.organization.id} entry={entry} named={organizations.length > 1} />
                ))
            )}
            {backups && <Backups backups={backups} />}
        </Layout>
    );
}

/** What goes out, as a row of tiles, and what never does. */
function WhatLeaves() {
    const sent: { icon: IconName; title: string; detail: string }[] = [
        { icon: 'runs', title: 'Run journals', detail: 'Every event, in order, with its sequence and hashes' },
        { icon: 'key', title: 'Signed evidence', detail: 'Each delivered change’s in-toto statement' },
        { icon: 'rules', title: 'Rule changes', detail: 'Versions proposed and put in force, and by whom' },
        { icon: 'chain', title: 'Organization journal', detail: 'Exports and retention changes, chained too' },
    ];
    return (
        <section className="rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5" aria-label="What is exported">
            <ol className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                {sent.map((item, index) => (
                    <li key={item.title} className="relative flex gap-3 rounded-lg bg-paper/70 p-3">
                        <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-sign text-white">
                            <Icon name={item.icon} className="size-4" />
                        </span>
                        <span className="min-w-0">
                            <span className="block text-sm font-medium">{item.title}</span>
                            <span className="block text-xs text-muted">{item.detail}</span>
                        </span>
                        {index < sent.length - 1 && (
                            <span
                                className="absolute top-1/2 -right-3 hidden size-3 -translate-y-1/2 text-live lg:block"
                                aria-hidden="true"
                            >
                                <Icon name="arrow" className="size-3" />
                            </span>
                        )}
                    </li>
                ))}
            </ol>
            <div className="mt-3 flex flex-wrap items-center gap-1.5 text-xs">
                <span className="mr-1 text-muted">Never sent:</span>
                {['the patch', 'the task', 'hidden text', 'tokens', 'keys'].map((never) => (
                    <span
                        key={never}
                        className="rounded-full border border-dashed border-rule px-2 py-0.5 text-muted line-through decoration-muted/60"
                    >
                        {never}
                    </span>
                ))}
            </div>
        </section>
    );
}

function OrganizationSection({ entry, named }: { entry: OrganizationExports; named: boolean }) {
    const { organization, destinations, canManage } = entry;
    return (
        <section className="mt-8" aria-labelledby={`exports-${organization.id}`}>
            <h2 id={`exports-${organization.id}`} className={named ? 'mb-3 text-lg font-semibold' : 'sr-only'}>
                {organization.name}
            </h2>
            <div className="grid gap-4 lg:grid-cols-2">
                <JournalCard journal={entry.journal} />
                <RetentionCard entry={entry} />
            </div>
            <h3 className="mt-8 mb-3 flex items-center gap-2 text-lg font-semibold">
                Destinations
                <span className="rounded-full bg-paper px-2 py-0.5 text-xs font-normal text-muted tabular-nums">
                    {destinations.length}
                </span>
            </h3>
            <div className="space-y-4">
                {destinations.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-rule bg-white/60 p-6 text-center text-sm text-muted">
                        Nothing is exported yet.{' '}
                        {canManage
                            ? 'Add a destination below: it gets the whole record so far, then each event as it happens.'
                            : 'A chief engineer can add a destination.'}
                    </div>
                ) : (
                    destinations.map((destination) => (
                        <DestinationCard key={destination.id} destination={destination} canManage={canManage} />
                    ))
                )}
            </div>
            {canManage && <AddDestination entry={entry} />}
        </section>
    );
}

function Card({ children, className = '' }: { children: ReactNode; className?: string }) {
    return <div className={`rounded-xl border border-rule bg-white p-4 shadow-sm sm:p-5 ${className}`}>{children}</div>;
}

function JournalCard({ journal }: { journal: OrganizationExports['journal'] }) {
    return (
        <Card>
            <div className="flex items-start gap-3">
                <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-tint text-sign">
                    <Icon name="chain" className="size-5" />
                </span>
                <div className="min-w-0">
                    <h3 className="font-semibold">Organization journal</h3>
                    <p className="text-sm text-muted">
                        Rule versions proposed and put in force, policy repositories linked, exports added or removed
                        and retention changes, each chained to the one before.
                    </p>
                </div>
            </div>
            <div className="mt-4 flex flex-wrap items-center gap-2 text-sm">
                <span className="rounded-full bg-paper px-2.5 py-1 tabular-nums">
                    {journal.events} {journal.events === 1 ? 'event' : 'events'}
                </span>
                {journal.verified ? (
                    <span className="flex items-center gap-1 rounded-full bg-good/40 px-2.5 py-1 text-ink">
                        <Icon name="check" className="size-3.5" /> Chain verified
                    </span>
                ) : (
                    <span className="flex items-center gap-1 rounded-full bg-stop/10 px-2.5 py-1 text-stop">
                        <Icon name="warning" className="size-3.5" /> The chain is broken
                    </span>
                )}
                {journal.head && journal.events > 0 && (
                    <span className="font-mono text-xs text-muted" title={journal.head}>
                        head {journal.head.slice(0, 12)}
                    </span>
                )}
            </div>
        </Card>
    );
}

function RetentionCard({ entry }: { entry: OrganizationExports }) {
    const { organization, retentionDays, canManage, destinations } = entry;
    const locking = destinations.filter((destination) => destination.settings.object_lock);
    const form = useForm({ days: retentionDays?.toString() ?? '' });
    const years = retentionDays ? retentionDays / 365 : 0;
    return (
        <Card>
            <div className="flex items-start gap-3">
                <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-tint text-sign">
                    <Icon name="lock" className="size-5" />
                </span>
                <div className="min-w-0">
                    <h3 className="font-semibold">Retention</h3>
                    <p className="text-sm text-muted">
                        {retentionDays
                            ? `Objects written to a bucket that locks them can’t be deleted or changed for ${retentionDays} days${years >= 1 ? ` (about ${years.toFixed(years % 1 ? 1 : 0)} ${years === 1 ? 'year' : 'years'})` : ''}.`
                            : 'No retention period. Set one to lock objects in buckets that support S3 Object Lock.'}
                    </p>
                </div>
            </div>
            <div className="mt-4" aria-hidden="true">
                <div className="h-2 overflow-hidden rounded-full bg-paper">
                    <div
                        className="h-full rounded-full bg-sign"
                        style={{ width: `${Math.min(100, ((retentionDays ?? 0) / 3650) * 100)}%` }}
                    />
                </div>
                <div className="mt-1 flex justify-between text-[11px] text-muted">
                    <span>none</span>
                    <span>10 years</span>
                </div>
            </div>
            <p className="mt-2 text-xs text-muted">
                {locking.length === 0
                    ? 'No bucket locks objects yet.'
                    : `${locking.length} ${locking.length === 1 ? 'bucket locks' : 'buckets lock'} objects for this long.`}
            </p>
            {canManage && (
                <form
                    className="mt-3 flex flex-wrap items-end gap-2"
                    onSubmit={(event) => {
                        event.preventDefault();
                        form.put(`/organizations/${organization.id}/retention`, { preserveScroll: true });
                    }}
                >
                    <div>
                        <label className="mb-1 block text-sm" htmlFor={`retention-${organization.id}`}>
                            Days
                        </label>
                        <input
                            id={`retention-${organization.id}`}
                            inputMode="numeric"
                            value={form.data.days}
                            onChange={(event) => form.setData('days', event.target.value)}
                            placeholder="None"
                            className={`${inputClass} w-32 tabular-nums`}
                        />
                    </div>
                    <button
                        type="submit"
                        disabled={form.processing}
                        className="rounded-md bg-sign px-3 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                    >
                        Save
                    </button>
                    {form.errors.days && <p className="w-full text-xs text-stop">{form.errors.days}</p>}
                </form>
            )}
        </Card>
    );
}

function status(destination: Destination): { label: string; dot: string; pulse: boolean; tone: string } {
    if (destination.failures > 0) {
        return { label: 'Failing', dot: 'bg-stop', pulse: true, tone: 'bg-stop/10 text-stop' };
    }
    if (destination.pending > 0) {
        return { label: 'Catching up', dot: 'bg-amber', pulse: true, tone: 'bg-amber/15 text-ink' };
    }
    return { label: 'Up to date', dot: 'bg-sign', pulse: false, tone: 'bg-good/40 text-ink' };
}

function DestinationCard({ destination, canManage }: { destination: Destination; canManage: boolean }) {
    const total = destination.exported + destination.pending;
    const share = total === 0 ? 100 : Math.round((destination.exported / total) * 100);
    const state = status(destination);
    const info = kinds[destination.kind];
    const { settings } = destination;
    return (
        <Card>
            <div className="flex flex-wrap items-start gap-3">
                {destination.kind === 'webhook' ? (
                    <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-rule bg-white text-sign">
                        <Icon name="webhook" className="size-5" />
                    </span>
                ) : (
                    <Logo service={destination.kind} name={info.name} size="size-10" />
                )}
                <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                        <h3 className="font-semibold">{destination.name}</h3>
                        <span className="text-xs text-muted">
                            {info.name} · {info.what}
                        </span>
                    </div>
                    <p className="truncate font-mono text-xs text-muted" title={destination.endpoint}>
                        {destination.endpoint}
                        {settings.bucket && `/${settings.bucket}/${settings.prefix ?? ''}`}
                    </p>
                </div>
                <span
                    className={`flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium ${state.tone}`}
                >
                    <Dot color={state.dot} pulse={state.pulse} size="size-2" />
                    {state.label}
                </span>
            </div>

            <div className="mt-4">
                <div className="flex items-baseline justify-between gap-2 text-sm">
                    <span>
                        <span className="font-semibold tabular-nums">{destination.exported.toLocaleString()}</span>{' '}
                        <span className="text-muted">sent</span>
                        {destination.pending > 0 && (
                            <>
                                {' · '}
                                <span className="font-semibold tabular-nums">
                                    {destination.pending.toLocaleString()}
                                </span>{' '}
                                <span className="text-muted">waiting</span>
                            </>
                        )}
                    </span>
                    <span className="text-xs text-muted tabular-nums">{share}%</span>
                </div>
                <div
                    className="mt-1.5 h-2.5 overflow-hidden rounded-full bg-paper"
                    role="progressbar"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={share}
                    aria-label={`${destination.name}: ${share}% of the record sent`}
                >
                    <div
                        className={`h-full rounded-full ${destination.failures > 0 ? 'bg-stop/70' : 'bg-sign'}`}
                        style={{ width: `${share}%` }}
                    />
                </div>
                <p className="mt-1.5 text-xs text-muted">
                    {destination.pending > 0 && destination.oldest_pending_at
                        ? `Behind by ${ago(destination.oldest_pending_at).replace(' ago', '')}. `
                        : ''}
                    {destination.last_success_at
                        ? `Last sent ${ago(destination.last_success_at)}.`
                        : 'Nothing sent yet.'}
                </p>
            </div>

            <ul className="mt-3 flex flex-wrap gap-1.5 text-xs" aria-label="How it is sent">
                {destination.kind === 's3' ? (
                    <Chip icon="key">Signed with Signature Version 4</Chip>
                ) : (
                    <Chip icon="key">Signed with Tollgate-Signature</Chip>
                )}
                {settings.index && <Chip icon="folder">Index {settings.index}</Chip>}
                {settings.region && <Chip icon="integrations">{settings.region}</Chip>}
                {settings.access_key_id && <Chip icon="key">Key {settings.access_key_id}</Chip>}
                {destination.kind === 's3' &&
                    (settings.object_lock ? (
                        <Chip icon="lock" strong>
                            Locked · {settings.object_lock}
                        </Chip>
                    ) : (
                        <Chip icon="lock">Not locked</Chip>
                    ))}
            </ul>

            {destination.last_error && destination.failures > 0 && (
                <div className="mt-3 flex flex-col gap-3 rounded-lg border border-stop/30 bg-stop/5 p-3 text-sm sm:flex-row sm:items-center">
                    <Icon name="warning" className="hidden size-4 text-stop sm:block" />
                    <span className="min-w-0 flex-1">
                        <span className="font-medium">Why it last failed:</span> {destination.last_error}{' '}
                        <span className="text-muted">
                            {destination.failures} {destination.failures === 1 ? 'try' : 'tries'} in a row
                            {destination.next_attempt_at &&
                                `, next at ${new Date(destination.next_attempt_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`}
                            . Runs go on meanwhile.
                        </span>
                    </span>
                    {canManage && (
                        <button
                            type="button"
                            onClick={() =>
                                router.post(`/exports/${destination.id}/attempts`, {}, { preserveScroll: true })
                            }
                            className="flex shrink-0 items-center gap-1 self-start rounded-md border border-rule bg-white px-3 py-1.5 text-sm hover:bg-paper sm:self-auto"
                        >
                            <Icon name="retry" className="size-3.5" /> Try again now
                        </button>
                    )}
                </div>
            )}

            {canManage && (
                <details className="mt-3 text-sm">
                    <summary className="cursor-pointer text-muted hover:text-ink">Remove</summary>
                    <div className="mt-2 flex flex-wrap items-center gap-3 rounded-lg bg-paper p-3">
                        <span className="min-w-0 flex-1 text-muted">
                            Nothing more is sent there. Its removal is recorded in the organization’s journal.
                        </span>
                        <button
                            type="button"
                            onClick={() => router.delete(`/exports/${destination.id}`, { preserveScroll: true })}
                            className="flex items-center gap-1 rounded-md border border-stop/40 bg-white px-3 py-1.5 text-stop hover:bg-stop/5"
                        >
                            <Icon name="trash" className="size-3.5" /> Remove {destination.name}
                        </button>
                    </div>
                </details>
            )}
        </Card>
    );
}

function Chip({ icon, children, strong = false }: { icon: IconName; children: ReactNode; strong?: boolean }) {
    return (
        <li
            className={`flex items-center gap-1 rounded-full px-2 py-0.5 ${strong ? 'bg-sign text-white' : 'bg-paper text-ink'}`}
        >
            <Icon name={icon} className="size-3" />
            {children}
        </li>
    );
}

function newSecret(): string {
    const bytes = new Uint8Array(24);
    crypto.getRandomValues(bytes);
    return `tgwh_${Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')}`;
}

function AddDestination({ entry }: { entry: OrganizationExports }) {
    const { organization, retentionDays } = entry;
    const form = useForm({
        kind: 'splunk' as Kind,
        name: '',
        endpoint: '',
        credential: '',
        secret: newSecret(),
        index: 'tollgate',
        region: '',
        bucket: '',
        prefix: 'tollgate/',
        access_key_id: '',
        object_lock: 'off' as 'off' | Lock,
    });
    const [copied, setCopied] = useState(false);
    const info = kinds[form.data.kind];
    const isBucket = form.data.kind === 's3';
    const field = (
        name: keyof typeof form.data,
        label: string,
        props: { placeholder?: string; secret?: boolean; mono?: boolean } = {},
    ) => (
        <div>
            <label className="mb-1 block text-sm" htmlFor={`export-${organization.id}-${name}`}>
                {label}
            </label>
            <input
                id={`export-${organization.id}-${name}`}
                type={props.secret ? 'password' : 'text'}
                autoComplete="off"
                value={form.data[name] as string}
                onChange={(event) => form.setData(name, event.target.value)}
                placeholder={props.placeholder}
                className={`${inputClass} ${props.mono ? 'font-mono' : ''}`}
            />
            {form.errors[name] && <p className="mt-1 text-xs text-stop">{form.errors[name]}</p>}
        </div>
    );

    return (
        <Card className="mt-4">
            <h3 className="mb-1 font-semibold">Add a destination</h3>
            <p className="mb-4 text-sm text-muted">
                It gets the whole record so far, oldest first, then each event within a minute or so. Credentials are
                encrypted and never shown again.
            </p>
            <div className="mb-4 grid gap-2 sm:grid-cols-3 lg:grid-cols-5" role="radiogroup" aria-label="Kind">
                {kindOrder.map((kind) => (
                    <button
                        key={kind}
                        type="button"
                        role="radio"
                        aria-checked={form.data.kind === kind}
                        aria-label={`${kinds[kind].name}, ${kinds[kind].what}`}
                        onClick={() => form.setData('kind', kind)}
                        className={`flex items-center gap-3 rounded-xl border p-3 text-left ${
                            form.data.kind === kind
                                ? 'border-sign bg-tint ring-1 ring-sign'
                                : 'border-rule hover:bg-paper'
                        }`}
                    >
                        {kind === 'webhook' ? (
                            <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-rule bg-white text-sign">
                                <Icon name="webhook" className="size-4" />
                            </span>
                        ) : (
                            <Logo service={kind} name={kinds[kind].name} size="size-9" />
                        )}
                        <span className="min-w-0">
                            <span className="block text-sm font-medium">{kinds[kind].name}</span>
                            <span className="block text-xs text-muted">{kinds[kind].what}</span>
                        </span>
                    </button>
                ))}
            </div>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    form.post(`/organizations/${organization.id}/exports`, {
                        preserveScroll: true,
                        onSuccess: () => {
                            form.reset();
                            form.setData('secret', newSecret());
                            setCopied(false);
                        },
                    });
                }}
            >
                <div className="grid gap-3 sm:grid-cols-2">
                    {field('name', 'Name', { placeholder: isBucket ? 'Audit archive' : 'Security SIEM' })}
                    {info.credential && field('credential', info.credential, { secret: true, mono: true })}
                </div>
                <div className="mt-3">
                    {field('endpoint', isBucket ? 'S3 endpoint' : 'Address', {
                        placeholder: info.endpoint,
                        mono: true,
                    })}
                    <p className="mt-1 text-xs text-muted">{info.help}</p>
                </div>
                {form.data.kind === 'elastic' && <div className="mt-3 sm:w-1/2">{field('index', 'Index')}</div>}
                {isBucket && (
                    <>
                        <div className="mt-3 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                            {field('bucket', 'Bucket', { placeholder: 'audit-log' })}
                            {field('prefix', 'Folder', { placeholder: 'tollgate/', mono: true })}
                            {field('region', 'Region', { placeholder: 'eu-west-1' })}
                            {field('access_key_id', 'Access key ID', { mono: true })}
                        </div>
                        <fieldset className="mt-4">
                            <legend className="mb-2 text-sm">Lock objects for the retention period</legend>
                            <div className="flex flex-wrap gap-1 rounded-lg border border-rule bg-white p-1 text-sm sm:inline-flex">
                                {(['off', 'governance', 'compliance'] as const).map((mode) => (
                                    <button
                                        key={mode}
                                        type="button"
                                        aria-pressed={form.data.object_lock === mode}
                                        onClick={() => form.setData('object_lock', mode)}
                                        className={`rounded-md px-3 py-1.5 capitalize ${
                                            form.data.object_lock === mode
                                                ? 'bg-sign text-white'
                                                : 'text-muted hover:bg-paper'
                                        }`}
                                    >
                                        {mode}
                                    </button>
                                ))}
                            </div>
                            <p className="mt-1 text-xs text-muted">
                                {form.data.object_lock === 'compliance'
                                    ? 'No one, not even the bucket’s owner, can delete or shorten a locked object.'
                                    : form.data.object_lock === 'governance'
                                      ? 'Only those the bucket’s owner allows can delete or shorten a locked object.'
                                      : 'The bucket must have Object Lock turned on to lock objects.'}{' '}
                                {form.data.object_lock !== 'off' &&
                                    (retentionDays
                                        ? `Each object stays locked for ${retentionDays} days.`
                                        : 'Set a retention period above first.')}
                            </p>
                            {form.errors.object_lock && (
                                <p className="mt-1 text-xs text-stop">{form.errors.object_lock}</p>
                            )}
                        </fieldset>
                    </>
                )}
                {!isBucket && (
                    <div className="mt-3 rounded-lg border border-amber/60 bg-amber/10 p-3">
                        <label className="mb-1 block text-sm font-medium" htmlFor={`export-${organization.id}-secret`}>
                            Signing secret
                        </label>
                        <div className="flex gap-2">
                            <input
                                id={`export-${organization.id}-secret`}
                                readOnly
                                value={form.data.secret}
                                className={`${inputClass} min-w-0 font-mono text-xs`}
                            />
                            <button
                                type="button"
                                onClick={async () => {
                                    setCopied(await copyText(form.data.secret));
                                }}
                                className="flex shrink-0 items-center gap-1 rounded-md border border-rule bg-white px-3 text-sm hover:bg-paper"
                            >
                                <Icon name={copied ? 'check' : 'copy'} className="size-4" />
                                {copied ? 'Copied' : 'Copy'}
                            </button>
                        </div>
                        <p className="mt-1 text-xs text-muted">
                            Copy it now: Tollgate never shows it again. Every delivery carries{' '}
                            <code className="font-mono">Tollgate-Signature: t=…,v1=…</code>, the HMAC-SHA256 of the
                            time, a dot and the body, and <code className="font-mono">Tollgate-Delivery</code>, which
                            names the records it holds.
                        </p>
                        {form.errors.secret && <p className="mt-1 text-xs text-stop">{form.errors.secret}</p>}
                    </div>
                )}
                <details className="mt-4 text-sm">
                    <summary className="cursor-pointer text-muted hover:text-ink">
                        How a receiver checks the chain
                    </summary>
                    <div className="mt-2 space-y-2 rounded-lg bg-paper p-3 text-xs text-muted">
                        <p>
                            Each journal record carries <code className="font-mono">seq</code>,{' '}
                            <code className="font-mono">kind</code>, <code className="font-mono">payload</code>,{' '}
                            <code className="font-mono">prev_hash</code> and <code className="font-mono">hash</code>.
                            The hash is SHA-256 over five fields, each written as its length (8 bytes, big-endian) and
                            then its bytes: <code className="font-mono">tollgate.journal.v1</code>, the sequence number
                            in decimal, the kind, the payload exactly as sent, and the previous hash’s 32 bytes (zeros
                            for the first).
                        </p>
                        <p>
                            Within one run, or the organization’s own journal, each record’s{' '}
                            <code className="font-mono">prev_hash</code> is the hash before it. A gap or an edit breaks
                            every hash after it. Records are keyed by their hash, so drop a repeat by its{' '}
                            <code className="font-mono">key</code>.
                        </p>
                    </div>
                </details>
                <button
                    type="submit"
                    disabled={form.processing}
                    className="mt-4 flex items-center gap-2 rounded-md bg-sign px-4 py-2 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                >
                    <Icon name="exports" className="size-4" />
                    Add {info.name}
                </button>
            </form>
        </Card>
    );
}
