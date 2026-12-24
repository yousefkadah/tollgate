import { Deferred, Link, router } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Layout, { Hash } from '../../components/Layout';
import { type About, type Entry, type Named, abouts, byDay, says } from '../../components/activity/says';
import { Icon } from '../../components/icons';
import { PersonMark } from '../../components/people/Person';
import { ProjectName } from '../../components/projects/Mark';
import { useChoice } from '../../components/projects/choice';

interface Check {
    /** Whether the journal is still the chain it was written as. */
    whole: boolean;
    head?: string | null;
    problem?: string;
}

interface Props {
    /** Those whose journal this person may read. */
    organizations: Named[];
    organization: number | null;
    about: About | null;
    /** Whether this isn't the newest page. */
    older?: boolean;
    activity: { entries: Entry[]; before: string | null } | null;
    check?: Check;
}

export default function Index({ organizations, organization, about, older, activity, check }: Props) {
    const { project, id: chosen } = useChoice();
    const address = (changes: Record<string, string | null>) => {
        const query = new URLSearchParams();
        const wanted: Record<string, string | null> = {
            project: chosen === null ? null : String(chosen),
            organization: chosen === null && organizations.length > 1 ? String(organization) : null,
            about,
            ...changes,
        };
        for (const [key, value] of Object.entries(wanted)) if (value) query.set(key, value);
        return query.size > 0 ? `/activity?${query}` : '/activity';
    };
    if (!activity) {
        return (
            <Layout title="Activity">
                <Heading />
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    Chief engineers, rule approvers and auditors read who did what.
                </p>
            </Layout>
        );
    }
    const days = byDay(activity.entries, new Date());
    return (
        <Layout title="Activity">
            <Heading>
                {organizations.length > 1 && chosen === null && (
                    <label className="text-sm">
                        <span className="sr-only">Organization</span>
                        <select
                            value={organization ?? ''}
                            onChange={(event) => router.get(address({ organization: event.target.value }))}
                            className="rounded-lg border border-rule bg-white px-3 py-2 font-medium"
                        >
                            {organizations.map((one) => (
                                <option key={one.id} value={one.id}>
                                    {one.name}
                                </option>
                            ))}
                        </select>
                    </label>
                )}
            </Heading>

            <Deferred data="check" fallback={<Chain state="reading" />}>
                <Checked check={check} />
            </Deferred>

            <nav aria-label="What it is about" className="mb-5 flex gap-1.5 overflow-x-auto pb-1">
                <Tab href={address({ about: null })} here={about === null} icon="layers" label="Everything" />
                {abouts.map((one) => (
                    <Tab
                        key={one.key}
                        href={address({ about: one.key })}
                        here={about === one.key}
                        icon={one.icon}
                        label={one.label}
                    />
                ))}
            </nav>

            {activity.entries.length === 0 ? (
                <p className="rounded-xl border border-dashed border-rule bg-white p-8 text-center text-muted">
                    {older
                        ? 'Nothing older.'
                        : project
                          ? `Nobody did anything here in ${project.name} yet.`
                          : 'Nobody did anything here yet.'}
                </p>
            ) : (
                <div className="space-y-6">
                    {days.map(({ day, entries }) => (
                        <section key={day} aria-label={day}>
                            <h2 className="mb-2 text-sm font-semibold text-muted">{day}</h2>
                            <ol className="overflow-hidden rounded-xl border border-rule bg-white shadow-sm">
                                {entries.map((entry) => (
                                    <Line key={entry.key} entry={entry} />
                                ))}
                            </ol>
                        </section>
                    ))}
                </div>
            )}

            <div className="mt-5 flex justify-between text-sm">
                {older ? <PageLink href={address({})}>Back to the newest</PageLink> : <span />}
                {activity.before && <PageLink href={address({ before: activity.before })}>Older</PageLink>}
            </div>
        </Layout>
    );
}

function Heading({ children }: { children?: ReactNode }) {
    return (
        <div className="mb-5 flex flex-wrap items-start justify-between gap-3">
            <div className="max-w-3xl">
                <h1 className="text-2xl font-semibold">Activity</h1>
                <p className="mt-2 text-sm text-muted">
                    Who did what, newest first. What agents did is on each run&apos;s own page.
                </p>
            </div>
            {children}
        </div>
    );
}

function Tab({
    href,
    here,
    icon,
    label,
}: {
    href: string;
    here: boolean;
    icon: 'layers' | (typeof abouts)[number]['icon'];
    label: string;
}) {
    return (
        <Link
            href={href}
            preserveScroll
            aria-current={here ? 'true' : undefined}
            className={`flex min-h-9 shrink-0 items-center gap-1.5 rounded-full border px-3.5 text-sm ${
                here
                    ? 'border-sign bg-sign font-medium text-white'
                    : 'border-rule bg-white hover:border-sign hover:text-sign'
            }`}
        >
            <Icon name={icon} />
            {label}
        </Link>
    );
}

function PageLink({ href, children }: { href: string; children: ReactNode }) {
    return (
        <Link
            href={href}
            className="flex min-h-10 items-center rounded-lg border border-rule bg-white px-4 font-medium hover:border-sign hover:text-sign"
        >
            {children}
        </Link>
    );
}

const tones = { yes: 'bg-good/40 text-sign', no: 'bg-stop/10 text-stop' };

function Line({ entry }: { entry: Entry }) {
    const said = says(entry);
    const at = new Date(entry.at);
    return (
        <li className="flex items-start gap-3 border-b border-rule/70 px-4 py-3 last:border-b-0">
            <span className="relative mt-0.5 shrink-0">
                {entry.by ? (
                    <PersonMark id={entry.by.id} name={entry.by.name} size="line" />
                ) : (
                    <span className="flex size-8 items-center justify-center rounded-full bg-ink text-white">
                        <Icon name="terminal" className="size-4" />
                    </span>
                )}
                <span
                    className={`absolute -right-2.5 -bottom-2 flex size-5 items-center justify-center rounded-full ring-2 ring-white ${
                        said.tone ? `bg-white ${tones[said.tone]}` : 'bg-tint text-sign'
                    }`}
                >
                    <Icon name={said.icon} className="size-3" />
                </span>
            </span>
            <div className="min-w-0 flex-1 pl-1 text-sm">
                <p className="[overflow-wrap:anywhere]">
                    <span className="font-medium">{entry.by?.name ?? 'Tollgate'}</span>{' '}
                    {said.href ? (
                        <Link href={said.href} className="hover:text-sign hover:underline">
                            {said.text}
                        </Link>
                    ) : (
                        said.text
                    )}
                    {entry.approved_by && (
                        <span className="text-muted">
                            , and <span className="font-medium text-ink">{entry.approved_by.name}</span> agreed
                        </span>
                    )}
                </p>
                {entry.title && <p className="truncate text-muted">{entry.title}</p>}
                {said.more && (
                    <p className="mt-0.5 line-clamp-2 [overflow-wrap:anywhere] whitespace-pre-line text-muted">
                        {said.more}
                    </p>
                )}
                {entry.project && (
                    <p className="mt-1 text-xs">
                        <ProjectName id={entry.project.id} name={entry.project.name} />
                    </p>
                )}
            </div>
            <time dateTime={entry.at} title={at.toLocaleString()} className="shrink-0 text-xs text-muted tabular-nums">
                {at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
            </time>
        </li>
    );
}

function Checked({ check }: { check?: Check }) {
    if (!check) return <Chain state="reading" />;
    return check.whole ? <Chain state="whole" head={check.head} /> : <Chain state="broken" problem={check.problem} />;
}

/** The journal as the chain it is: each entry holds the fingerprint of the one before. */
function Chain({
    state,
    head,
    problem,
}: {
    state: 'reading' | 'whole' | 'broken';
    head?: string | null;
    problem?: string;
}) {
    const broken = state === 'broken';
    return (
        <div
            role={broken ? 'alert' : 'status'}
            className={`mb-5 flex flex-wrap items-center gap-x-4 gap-y-2 rounded-xl border bg-white px-4 py-3 text-sm shadow-sm ${
                broken ? 'border-stop' : 'border-rule'
            }`}
        >
            <span aria-hidden="true" className="flex items-center">
                {[0, 1, 2, 3].map((link) => (
                    <span key={link} className="flex items-center">
                        {link > 0 && (
                            <span
                                className={`h-0.5 w-3 ${broken && link === 2 ? 'bg-transparent' : state === 'whole' ? 'bg-sign' : 'bg-rule'}`}
                            />
                        )}
                        <span
                            className={`flex size-5 items-center justify-center rounded border-2 ${
                                broken && link >= 2
                                    ? 'border-stop text-stop'
                                    : state === 'reading'
                                      ? 'animate-pulse border-rule'
                                      : 'border-sign text-sign'
                            }`}
                        >
                            {state !== 'reading' && (
                                <Icon name={broken && link >= 2 ? 'close' : 'check'} className="size-3" />
                            )}
                        </span>
                    </span>
                ))}
            </span>
            <p className="min-w-0 flex-1 basis-60">
                {state === 'reading' && <span className="text-muted">Checking that nobody changed this record…</span>}
                {state === 'whole' && (
                    <>
                        <span className="font-medium">Nothing here was changed.</span>{' '}
                        <span className="text-muted">
                            Each entry holds the fingerprint of the one before it
                            {head && (
                                <>
                                    , up to <Hash value={head} />
                                </>
                            )}
                            .
                        </span>
                    </>
                )}
                {broken && (
                    <>
                        <span className="font-medium text-stop">Someone changed this record.</span> {problem}
                    </>
                )}
            </p>
        </div>
    );
}
