import { Form, Link, usePage } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import Layout from '../../components/Layout';
import DraftNote from '../../components/helper/DraftNote';
import { useDraft } from '../../components/helper/store';
import { Icon } from '../../components/icons';
import { services } from '../../components/integrations/services';
import { isSource } from '../../components/projects/hears';
import RulesEditor, {
    PathNames,
    askFor,
    editorSections,
    openTests,
    problems,
    protectedFrom,
    readDocument,
} from '../../components/rules/Editor';
import { Segmented, Switch } from '../../components/rules/fields';
import { ChangeList, changes } from '../../components/rules/summary';
import type { RuleDocument, RuleOptions, RuleSet } from '../../types';

interface Props {
    ruleSet: RuleSet;
    /** The rules in force. */
    document: RuleDocument;
    basedOn: number | null;
    /** The version that waits for approval, where the form goes on from that one. */
    waiting: { id: number; number: number; document: RuleDocument } | null;
    options: RuleOptions;
    /** Whether one person is the whole organization, and so approves their own rules. */
    alone: boolean;
    /** The paths that keep a test writer from the tests in the rules the form starts from. */
    closedTests: string[];
}

const levelNotes: Record<RuleSet['level'], string> = {
    org: 'Organization rules apply to every project.',
    team: 'Team rules apply to the team’s projects, on top of the organization’s.',
    repo: 'Repository rules apply to one project, on top of its organization’s and team’s.',
};

const pretty = (document: RuleDocument) => JSON.stringify(document, null, 2);
const same = (one: RuleDocument, other: RuleDocument) => JSON.stringify(one) === JSON.stringify(other);

type Wish = keyof typeof switchedOn;

/** What the page that sent the person here asked to turn on, if one did. */
const turnOn = (url: string): Wish | null => {
    const asked = new URLSearchParams(url.split(/[?#]/)[1] ?? '').get('turn_on');
    return asked !== null && Object.hasOwn(switchedOn, asked) ? (asked as Wish) : null;
};

const switchedOn = {
    retry_checks: 'Retry failed checks',
    start_marked: 'Start marked tickets',
    follow_requests: 'Follow up on pull requests',
    test_writer: 'Let a test writer in',
    sentry: 'Proposals from Sentry',
    pagerduty: 'Proposals from PagerDuty',
    datadog: 'Proposals from Datadog',
};

/** The rules with what was asked for switched on. */
const switchOn = (document: RuleDocument, asked: Wish, closedTests: string[]): RuleDocument => {
    if (asked === 'test_writer') return openTests(document, closedTests);
    if (isSource(asked)) return askFor(document, asked, closedTests);
    return { ...document, automatic: { ...document.automatic, [asked]: true } };
};

/** What was switched on in the form for the person who came here for it, and what to look at. */
function SwitchedOn({
    asked,
    start,
    document,
    closedTests,
}: {
    asked: Wish;
    /** The rules before anything was switched on, and as they are in the form now. */
    start: RuleDocument;
    document: RuleDocument;
    closedTests: string[];
}) {
    if (asked === 'test_writer') {
        return (
            <p>
                Your tests moved from the protected files to the places for tests, in the Tests section below. An agent
                that writes only tests may change them now, and whoever writes the code still can’t. Propose the change,
                and it applies once it is approved.
            </p>
        );
    }
    if (!isSource(asked)) {
        return (
            <p>
                “{switchedOn[asked]}” is switched on in the By itself section below. Look it over, then propose the
                change. It applies once it is approved.
            </p>
        );
    }
    const moved = asked === 'sentry' ? closedTests : [];
    const before = [...(start.tests?.paths ?? []), ...moved];
    const places = (document.tests?.paths ?? []).filter((path) => !before.includes(path));
    const opened = (document.writable ?? []).filter((path) => !start.writable?.includes(path));
    const held = protectedFrom(document, asked);
    return (
        <>
            <p>
                This turns on proposals from {services[asked].name}. Look at the paths in the{' '}
                <a href="#proposals" className="text-sign hover:underline">
                    Proposals from production
                </a>{' '}
                section below, then propose the change. It applies once it is approved.
                {moved.length > 0 &&
                    ' Your tests move from the protected files to the places for tests. Then an agent that writes only tests may change them, and one that writes the code still can’t.'}
            </p>
            {start.writable && places.length > 0 && (
                <p className="mt-2">
                    Your rules name where agents may work. <PathNames paths={places} />{' '}
                    {places.length === 1 ? 'is a place' : 'are places'} for tests now. Only an agent that writes nothing
                    else may work there.
                </p>
            )}
            {start.writable && opened.length > 0 && (
                <p className="mt-2">
                    Your rules name where agents may work. <PathNames paths={opened} />{' '}
                    {opened.length === 1 ? 'is' : 'are'} there now too, for every agent.
                </p>
            )}
            {held.length > 0 && (
                <p className="mt-2 font-medium">
                    These rules protect <PathNames paths={held} />, so nobody could write there yet. Decide whether that
                    stays protected, or give the proposals other paths.
                </p>
            )}
        </>
    );
}

export default function Create({ ruleSet, document: original, basedOn, waiting, options, alone, closedTests }: Props) {
    const wish = turnOn(usePage().url);
    const opened = useDraft('rules');
    // What someone just pressed comes before what the helper wrote earlier.
    const draft = wish === null && opened?.fields.rule_set === ruleSet.id ? opened.fields : null;
    // A draft adds to the rules it was made from, so it isn't laid over newer ones.
    const outdated = draft !== null && (draft.based_on ?? null) !== basedOn;
    const start = waiting?.document ?? original;
    const [wished] = useState(() => (wish ? switchOn(start, wish, closedTests) : start));
    const [document, setDocument] = useState<RuleDocument>(() => (draft && !outdated ? draft.document : wished));
    const asked = wish !== null && !same(wished, start) ? wish : null;
    const [view, setView] = useState<'form' | 'json'>('form');
    const [json, setJson] = useState(() => pretty(document));
    const [jsonError, setJsonError] = useState<string | null>(null);
    const [shadow, setShadow] = useState(false);

    // Whoever approves a version replaces the one in force, so all that differs from that one is
    // shown, also what a version that waits brings.
    const changed = useMemo(() => changes(original, document), [original, document]);
    const edited = !same(original, document);
    const repeats = waiting !== null && same(waiting.document, document);
    const found = problems(document);

    const showJson = () => {
        setJson(pretty(document));
        setJsonError(null);
        setView('json');
    };

    const editJson = (text: string) => {
        setJson(text);
        try {
            const read = readDocument(JSON.parse(text));
            if (typeof read === 'string') {
                setJsonError(read);
                return;
            }
            setDocument(read);
            setJsonError(null);
        } catch (error) {
            setJsonError(error instanceof Error ? error.message : 'This is not valid JSON yet.');
        }
    };

    return (
        <Layout title={`Propose ${ruleSet.name}`}>
            <p className="text-sm text-muted">
                <Link href="/rule-sets" className="hover:underline">
                    Rules
                </Link>{' '}
                /{' '}
                <Link href={`/rule-sets/${ruleSet.id}`} className="hover:underline">
                    {ruleSet.name}
                </Link>{' '}
                / new version
            </p>
            <div className="mt-1 mb-6 flex flex-wrap items-end justify-between gap-4">
                <div>
                    <h1 className="text-2xl font-semibold">Propose a new version</h1>
                    <p className="mt-1 max-w-2xl text-sm text-muted">
                        {waiting
                            ? `Starts from v${waiting.number}, which still waits for approval. `
                            : basedOn
                              ? `Starts from v${basedOn}, the version in force. `
                              : ''}
                        {waiting && basedOn !== null && (
                            <>
                                <Link
                                    href={`/rule-sets/${ruleSet.id}/versions/create?${wish ? `turn_on=${wish}&` : ''}from=in_force`}
                                    className="text-sign hover:underline"
                                >
                                    Start from v{basedOn} instead
                                </Link>
                                .{' '}
                            </>
                        )}
                        {levelNotes[ruleSet.level]} Lower levels can only add restrictions. Nothing changes until{' '}
                        {alone ? 'you approve it on the next page' : 'a second admin approves it'}.
                    </p>
                </div>
                <Segmented
                    label="Edit the rules as"
                    value={view}
                    options={[
                        { value: 'form', label: 'Form' },
                        { value: 'json', label: 'JSON' },
                    ]}
                    onChange={(next) => (next === 'json' ? showJson() : setView('form'))}
                />
            </div>

            {draft && !outdated && (
                <DraftNote
                    next={`Read what changes, then propose it. ${alone ? 'You approve it on the next page.' : 'A second admin approves it.'}`}
                />
            )}
            {outdated && (
                <p className="mb-5 rounded-xl bg-amber/10 px-4 py-3 text-sm ring-1 ring-amber/50">
                    These rules changed since the helper wrote its version, so it isn&apos;t shown here. Ask it again.
                </p>
            )}

            <div className="grid items-start gap-6 pb-20 lg:grid-cols-[minmax(0,1fr)_20rem] lg:pb-0">
                <div className="min-w-0">
                    {view === 'form' ? (
                        <>
                            {jsonError && (
                                <p className="mb-4 rounded-lg border border-amber/60 bg-amber/10 px-4 py-3 text-sm">
                                    The JSON had a mistake, so the form shows the last version of it that could be read.
                                </p>
                            )}
                            {wish && (
                                <div className="mb-4 flex items-start gap-2 rounded-xl border border-sign/40 bg-sign/5 p-4 text-sm">
                                    <Icon
                                        name={
                                            wish === 'test_writer' ? 'lock' : isSource(wish) ? 'proposals' : 'autopilot'
                                        }
                                        className="mt-0.5 size-4 shrink-0 text-sign"
                                    />
                                    <div className="min-w-0">
                                        {asked ? (
                                            <SwitchedOn
                                                asked={asked}
                                                start={start}
                                                document={document}
                                                closedTests={closedTests}
                                            />
                                        ) : waiting ? (
                                            <p>
                                                v{waiting.number}, which still waits for approval, does this already.{' '}
                                                <Link
                                                    href={`/rule-versions/${waiting.id}`}
                                                    className="text-sign hover:underline"
                                                >
                                                    Read v{waiting.number}
                                                </Link>
                                            </p>
                                        ) : (
                                            <p>
                                                {basedOn ? `v${basedOn}, the version in force, does` : 'These rules do'}{' '}
                                                this already.
                                            </p>
                                        )}
                                    </div>
                                </div>
                            )}
                            <RulesEditor
                                document={document}
                                onChange={setDocument}
                                options={options}
                                closedTests={closedTests}
                            />
                        </>
                    ) : (
                        <div className="rounded-xl border border-rule bg-white p-4">
                            <label htmlFor="rules-json" className="text-sm font-medium">
                                The same rules, as JSON
                            </label>
                            <p className="mt-0.5 mb-3 text-sm text-muted">
                                Edits here show up in the form, and the other way round.
                            </p>
                            <textarea
                                id="rules-json"
                                value={json}
                                onChange={(event) => editJson(event.target.value)}
                                rows={28}
                                spellCheck={false}
                                className={`w-full rounded-lg border bg-paper/40 p-3 font-mono text-xs leading-5 ${jsonError ? 'border-stop' : 'border-rule'}`}
                            />
                            {jsonError && <p className="mt-1 text-sm text-stop">{jsonError}</p>}
                        </div>
                    )}
                </div>

                <aside id="propose" className="scroll-mt-6 space-y-4 lg:sticky lg:top-6">
                    <div className="rounded-xl border border-rule bg-white">
                        <div className="flex items-center justify-between border-b border-rule px-4 py-3">
                            <h2 className="text-sm font-semibold">
                                {basedOn ? `Changes from v${basedOn}` : 'What this version sets'}
                            </h2>
                            {edited && (
                                <button
                                    type="button"
                                    onClick={() => {
                                        setDocument(original);
                                        setJson(pretty(original));
                                        setJsonError(null);
                                    }}
                                    className="text-xs text-muted hover:text-ink hover:underline"
                                >
                                    Undo all
                                </button>
                            )}
                        </div>
                        <div className="max-h-[45vh] overflow-y-auto px-4 py-2">
                            <ChangeList
                                items={changed}
                                empty={
                                    edited
                                        ? 'Only details the summary doesn’t show have changed.'
                                        : 'Nothing changed yet.'
                                }
                                stacked
                            />
                        </div>
                    </div>

                    <Form
                        action={`/rule-sets/${ruleSet.id}/versions`}
                        method="post"
                        options={{ preserveScroll: true, preserveState: true }}
                        className="rounded-xl border border-rule bg-white p-4"
                    >
                        {({ errors, processing }) => (
                            <>
                                <input type="hidden" name="document" value={JSON.stringify(document)} />
                                {shadow && <input type="hidden" name="shadow" value="1" />}
                                {errors.document && (
                                    <div
                                        role="alert"
                                        className="mb-4 rounded-lg border border-stop/40 bg-stop/10 px-3 py-2 text-sm text-stop"
                                    >
                                        <p className="font-medium">The rules were refused</p>
                                        <p className="mt-0.5">{errors.document}</p>
                                    </div>
                                )}
                                <Switch
                                    checked={shadow}
                                    onChange={setShadow}
                                    label="Try it in shadow mode"
                                    description="Report what it would stop on every run, without enforcing it."
                                />
                                {found.length > 0 && (
                                    <ul className="mt-4 space-y-1 rounded-lg bg-amber/10 px-3 py-2 text-xs ring-1 ring-amber/50">
                                        {found.map((problem) => (
                                            <li key={problem}>{problem}</li>
                                        ))}
                                    </ul>
                                )}
                                <button
                                    type="submit"
                                    disabled={
                                        processing ||
                                        (!edited && basedOn !== null) ||
                                        repeats ||
                                        found.length > 0 ||
                                        jsonError !== null
                                    }
                                    className="mt-4 w-full rounded-lg bg-sign px-4 py-2.5 font-medium text-white hover:bg-sign-deep disabled:cursor-not-allowed disabled:opacity-50"
                                >
                                    <span className="flex items-center justify-center gap-2">
                                        <Icon name="check" className="size-4" />
                                        {processing ? 'Proposing…' : 'Propose for approval'}
                                    </span>
                                </button>
                                <p className="mt-2 text-center text-xs text-muted">
                                    {repeats
                                        ? `v${waiting.number} says all of this and waits for approval.`
                                        : edited || basedOn === null
                                          ? alone
                                              ? 'You approve it on the next page before it takes effect.'
                                              : 'A second admin approves it before it takes effect.'
                                          : 'Change something to propose a new version.'}
                                </p>
                            </>
                        )}
                    </Form>

                    {view === 'form' && (
                        <nav aria-label="Sections" className="hidden px-1 lg:block">
                            <p className="mb-1 text-xs font-medium text-muted uppercase">Sections</p>
                            <ul className="space-y-0.5 text-sm">
                                {editorSections.map((section) => (
                                    <li key={section.id}>
                                        <a
                                            href={`#${section.id}`}
                                            className="flex items-center gap-2 rounded-lg px-2 py-1.5 text-muted hover:bg-white hover:text-ink"
                                        >
                                            <Icon name={section.icon} className="size-4" />
                                            {section.title}
                                        </a>
                                    </li>
                                ))}
                            </ul>
                        </nav>
                    )}
                </aside>
            </div>

            {edited && (
                <a
                    href="#propose"
                    className="fixed inset-x-4 bottom-4 z-10 rounded-full bg-sign px-4 py-3 text-center text-sm font-medium text-white shadow-lg lg:hidden"
                >
                    {changed.length === 0
                        ? 'Review'
                        : `Review ${changed.length === 1 ? '1 change' : `${changed.length} changes`}`}{' '}
                    and propose ↓
                </a>
            )}
        </Layout>
    );
}
