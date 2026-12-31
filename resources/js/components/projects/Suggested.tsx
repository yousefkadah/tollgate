import { Form, Link, router } from '@inertiajs/react';
import { type ReactNode, useRef, useState } from 'react';

import type { Project } from '../../types';
import CommandBox from '../CommandBox';
import { Text } from '../changes/Text';
import { Icon, type IconName } from '../icons';
import { Logo } from '../logos';
import { hostNames } from '../map/LoopScene';
import { type StepperItem, Stepper } from '../progress';
import { LeftOut } from './LeftOut';
import { LetClaude } from './LetClaude';
import { Mark } from './Prepare';
import { Simulator } from './Simulator';
import type { Simulated } from './simulation';

interface TriedCheck {
    name: string;
    came_to: 'passed' | 'failed' | 'timed_out' | 'proves_nothing';
    seconds: number;
    printed: string;
}

/** A project someone's own Claude Code prepared, and what came of Tollgate's own try. */
export interface Suggestion {
    id: number;
    /** Its folder on this computer, unless it was read on its code host. */
    folder: string | null;
    name: string;
    about: string;
    why_here: string | null;
    branch: string;
    dockerfile: string | null;
    image: string | null;
    checks: { name: string; command: string }[];
    services: string[];
    protected: string[];
    sensitive: string[];
    wait_for: string[];
    watch_out: string[];
    uses: { project: string; how: string | null }[];
    trial: {
        commit: string | null;
        problem: string | null;
        printed: string | null;
        checks: TriedCheck[];
        /** Paths that link to other repositories, which no copy holds. */
        submodules: string[];
        /** Whether nothing says where they lead. */
        stray_submodules: boolean;
    } | null;
    /** The step of the try that is under way. */
    doing: 'image' | 'checks' | 'broken_code' | null;
    proven: boolean;
    /** Stands for exactly what is shown, so that nothing else is added. */
    seen: string;
    /** Where its changes can go. */
    places: {
        host: Project['code_host'];
        repo: string;
        connected: boolean;
        /** The account it would go through on its code host. */
        integration_id?: number;
        account?: string | null;
    }[];
}

const came: Record<TriedCheck['came_to'], string> = {
    passed: 'passed',
    failed: 'failed',
    timed_out: 'took too long',
    proves_nothing: 'passes, but doesn’t notice broken code',
};

const time = (seconds: number) =>
    seconds < 90 ? `${Math.max(seconds, 1)} s` : `${Math.round(seconds / 60).toLocaleString()} min`;

/** How a suggestion stands, for its mark, its place on the road and its words. */
function standingOf({ proven, trial, doing }: Suggestion) {
    if (doing) return { state: 'current', label: 'Trying it now', look: 'bg-tint text-sign', icon: 'waiting' } as const;
    if (proven) return { state: 'done', label: 'Ready to add', look: 'bg-good/25 text-ink', icon: 'check' } as const;
    if (trial) return { state: 'failed', label: 'Needs a fix', look: 'bg-stop/10 text-stop', icon: 'warning' } as const;
    return { state: 'waiting', label: 'Not tried yet', look: 'bg-paper text-muted', icon: 'waiting' } as const;
}

/** Where its code is, which stays when it is handed in again as a new suggestion. */
const whereOf = ({ folder, places }: Suggestion) => folder ?? places[0].repo;

/** The projects waiting to be read and added, in the order Claude Code advises. */
export function Suggestions({
    organization,
    suggestions,
    claude,
    skilled,
}: {
    organization: number;
    suggestions: Suggestion[];
    /** Whether one press has their own Claude Code go on with one. */
    claude: boolean;
    /** Whether it knows the words for doing so in a terminal. */
    skilled: boolean;
}) {
    const [picked, setPicked] = useState<string | null>();
    const list = useRef<HTMLOListElement>(null);
    const open =
        picked === null || suggestions.some((one) => whereOf(one) === picked) ? picked : whereOf(suggestions[0]);
    const ready = suggestions.filter((suggestion) => suggestion.proven).length;
    const go = (index: number) => {
        setPicked(whereOf(suggestions[index]));
        // Once the card that was open has closed, since that moves this one.
        requestAnimationFrame(() =>
            list.current?.children[index]?.scrollIntoView({ behavior: 'smooth', block: 'start' }),
        );
    };
    return (
        <section className="mb-8" aria-label="Prepared by your Claude Code">
            <h2 className="text-lg font-medium">Prepared by your Claude Code</h2>
            <p className="mt-1 mb-4 text-sm text-muted">
                {ready} of {suggestions.length} ready to add. Claude Code wrote these, so read each before you add it.
                Tollgate ran the checks itself.
            </p>
            {suggestions.length > 1 && (
                <div className="mb-4 rounded-xl border border-rule bg-white p-4">
                    <Stepper
                        items={suggestions.map((suggestion) => {
                            const { state, label } = standingOf(suggestion);
                            return { label: suggestion.name, detail: label, state };
                        })}
                        picked={suggestions.findIndex((one) => whereOf(one) === open)}
                        onPick={go}
                    />
                </div>
            )}
            <ol ref={list} className="space-y-4">
                {suggestions.map((suggestion, index) => (
                    <Card
                        key={whereOf(suggestion)}
                        organization={organization}
                        suggestion={suggestion}
                        claude={claude}
                        skilled={skilled}
                        number={index + 1}
                        open={whereOf(suggestion) === open}
                        toggle={() => setPicked(whereOf(suggestion) === open ? null : whereOf(suggestion))}
                    />
                ))}
            </ol>
        </section>
    );
}

function Card({
    organization,
    suggestion,
    claude,
    skilled,
    number,
    open,
    toggle,
}: {
    organization: number;
    suggestion: Suggestion;
    claude: boolean;
    skilled: boolean;
    number: number;
    open: boolean;
    toggle: () => void;
}) {
    const { id, name, about, why_here: why, trial, doing, proven, watch_out: watchOut } = suggestion;
    const standing = standingOf(suggestion);
    const failed = !!trial && !proven && !doing;
    // Only a try that ran to its end says what the checks would do.
    const known =
        !!trial &&
        !doing &&
        !trial.problem &&
        trial.checks.every(({ came_to: came }) => came === 'passed' || came === 'proves_nothing');
    // Unless they chose, a failed one opens on what can fix it.
    const [shown, setShown] = useState<'simulator' | 'claude' | 'none'>();
    // The words name a folder's project, and one that was read on its code host has no folder here.
    const asks = skilled && suggestion.folder !== null;
    const first = failed && !claude && asks ? 'claude' : 'none';
    const panel = shown === 'simulator' && !known ? 'none' : (shown ?? first);
    const show = (which: 'simulator' | 'claude') => setShown(panel === which ? 'none' : which);
    return (
        <li className="scroll-mt-20 rounded-xl border border-rule bg-white shadow-sm">
            <h3>
                <button
                    type="button"
                    aria-expanded={open}
                    onClick={toggle}
                    className="flex w-full items-start gap-3 p-4 text-left sm:p-5"
                >
                    <Mark done={false} number={number} />
                    <span className="min-w-0 flex-1">
                        <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
                            <span className="font-semibold break-words">{name}</span>
                            <span
                                className={`flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium ${standing.look}`}
                            >
                                <Icon name={standing.icon} className="size-3" />
                                {standing.label}
                            </span>
                        </span>
                        <span className="mt-1 block text-sm break-words">
                            <Text text={about} />
                        </span>
                        {why && (
                            <span className="mt-1 block text-sm break-words text-muted">
                                <Text text={why} />
                            </span>
                        )}
                    </span>
                    <Icon
                        name="arrow"
                        className={`mt-1.5 size-5 shrink-0 text-sign transition-transform ${open ? 'rotate-90' : ''}`}
                    />
                </button>
            </h3>
            {open && (
                <div className="space-y-5 border-t border-rule p-4 sm:p-5">
                    <Stepper items={trialSteps(suggestion)} />
                    {watchOut.length > 0 && (
                        <ul className="space-y-1.5 rounded-lg bg-amber/10 p-3 text-sm ring-1 ring-amber/50">
                            {watchOut.map((text) => (
                                <li key={text} className="flex items-start gap-2">
                                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                                    <span className="min-w-0 break-words">
                                        <Text text={text} />
                                    </span>
                                </li>
                            ))}
                        </ul>
                    )}
                    {trial?.problem && <Failure title={trial.problem} printed={trial.printed ?? ''} />}
                    <Checks suggestion={suggestion} />
                    {trial && trial.submodules.length > 0 && (
                        <LeftOut paths={trial.submodules} stray={trial.stray_submodules} />
                    )}
                    <dl className="grid gap-4 text-sm sm:grid-cols-2">
                        <Fact icon="branch" label="Runs start from">
                            <code className="font-mono text-xs">{suggestion.branch}</code>
                            {trial?.commit && (
                                <span className="text-xs text-muted"> at {trial.commit.slice(0, 7)}</span>
                            )}
                        </Fact>
                        <Fact icon="lock" label="No agent may change">
                            <Patterns patterns={suggestion.protected} none="Nothing is protected." />
                        </Fact>
                        {suggestion.sensitive.length > 0 && (
                            <Fact icon="gauge" label="A change here adds to the risk">
                                <Patterns patterns={suggestion.sensitive} />
                            </Fact>
                        )}
                        {suggestion.wait_for.length > 0 && (
                            <Fact icon="waiting" label="Waits for these on the pull request">
                                <Patterns patterns={suggestion.wait_for} />
                            </Fact>
                        )}
                        {suggestion.uses.length > 0 && (
                            <Fact icon="chain" label="Uses">
                                <ul>
                                    {suggestion.uses.map((use) => (
                                        <li key={use.project} className="break-words">
                                            {use.project}
                                            {use.how && <span className="text-muted">: {use.how}</span>}
                                        </li>
                                    ))}
                                </ul>
                            </Fact>
                        )}
                    </dl>
                    <details className="text-sm">
                        <summary className="cursor-pointer text-sign">What the checks run in</summary>
                        <div className="mt-2 space-y-2">
                            <p className="break-all text-muted">
                                {suggestion.image ?? 'The image is not built yet.'}
                                {suggestion.services.length > 0 && `, beside ${suggestion.services.join(' and ')}`}
                            </p>
                            {suggestion.dockerfile && (
                                <pre className="overflow-x-auto rounded-lg bg-ink p-3 font-mono text-xs text-white">
                                    {suggestion.dockerfile.trim()}
                                </pre>
                            )}
                            <p className="break-all text-muted">Read from {whereOf(suggestion)}</p>
                        </div>
                    </details>
                    {(known || asks) && (
                        <div>
                            <div className="flex flex-wrap gap-2">
                                {known && (
                                    <Toggle on={panel === 'simulator'} icon="autopilot" click={() => show('simulator')}>
                                        See what would happen
                                    </Toggle>
                                )}
                                {asks && (
                                    <Toggle on={panel === 'claude'} icon="terminal" click={() => show('claude')}>
                                        Ask your Claude Code
                                    </Toggle>
                                )}
                            </div>
                            {panel !== 'none' && (
                                <div className="mt-3">
                                    {panel === 'simulator' ? (
                                        <Simulator name={name} project={simulated(suggestion)} />
                                    ) : (
                                        <Ask name={name} failed={failed} />
                                    )}
                                </div>
                            )}
                        </div>
                    )}
                    {proven && !doing ? (
                        <Add suggestion={suggestion} />
                    ) : (
                        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-rule pt-4">
                            <p className="min-w-0 flex-1 basis-60 text-sm text-muted">
                                {failed
                                    ? 'It can’t be added yet: with checks like these, no change could be trusted. Claude Code can fix it.'
                                    : 'Tollgate tries its checks first. This page follows along by itself.'}
                            </p>
                            {claude && !doing && (
                                <LetClaude
                                    organization={organization}
                                    sent={{ suggestion_id: id }}
                                    says={failed ? 'Let Claude fix it' : 'Try its checks'}
                                />
                            )}
                            <Leave id={id} name={name} />
                        </div>
                    )}
                </div>
            )}
        </li>
    );
}

/** How far Tollgate has got with trying it. */
function trialSteps({ trial, doing, dockerfile, image, checks, proven }: Suggestion): StepperItem[] {
    const bad = trial?.checks.filter(({ came_to: came }) => came === 'failed' || came === 'timed_out').length ?? 0;
    const blind = trial?.checks.filter(({ came_to: came }) => came === 'proves_nothing').length ?? 0;
    // Rules for every project may add checks to the ones it brings.
    const count = trial?.checks.length || checks.length;
    const steps = [
        ...(dockerfile
            ? [{ key: 'image', label: 'Image', done: 'built', failed: 'not built', bad: !!trial?.problem && !image }]
            : []),
        {
            key: 'checks',
            label: 'Checks',
            done: count === 1 ? 'passes' : `all ${count} pass`,
            failed: bad > 0 ? `${bad} of ${count} fail` : 'couldn’t run',
            bad: bad > 0 || !!trial?.problem,
        },
        {
            key: 'broken_code',
            label: 'Broken code',
            done: blind > 0 ? `${count - blind} of ${count} notice` : 'noticed',
            failed: 'nothing noticed',
            bad: !!trial && !proven,
        },
    ];
    const now = doing ? steps.findIndex(({ key }) => key === doing) : trial ? steps.findIndex((step) => step.bad) : 0;
    const last = trial && !doing && now === -1;
    return [
        { label: 'Read', detail: 'by Claude Code', state: 'done' },
        ...steps.map(({ label, done, failed }, index): StepperItem => {
            if (last || index < now) return { label, detail: done, state: 'done' };
            if (index > now || (!doing && !trial)) return { label, detail: 'next', state: 'waiting' };
            return doing ? { label, detail: 'now', state: 'current' } : { label, detail: failed, state: 'failed' };
        }),
        { label: 'Added', detail: 'by you', state: last ? 'current' : 'waiting' },
    ];
}

function simulated(suggestion: Suggestion): Simulated {
    const checks = suggestion.trial?.checks ?? [];
    const place = suggestion.places.find(({ connected }) => connected) ?? suggestion.places[0];
    return {
        ...suggestion,
        checks,
        blind: checks.filter(({ came_to: came }) => came === 'proves_nothing').map(({ name }) => name),
        host: place.host,
        hostName: hostNames[place.host],
    };
}

function Toggle({
    on,
    icon,
    click,
    children,
}: {
    on: boolean;
    icon: IconName;
    click: () => void;
    children: ReactNode;
}) {
    return (
        <button
            type="button"
            aria-expanded={on}
            onClick={click}
            className={`flex min-h-10 items-center gap-1.5 rounded-lg border px-3 text-sm font-medium ${
                on ? 'border-sign bg-tint text-sign' : 'border-rule bg-white text-sign hover:border-sign'
            }`}
        >
            <Icon name={icon} />
            {children}
        </button>
    );
}

/** Ready words for their own Claude Code, which knows this project and can try again. */
function Ask({ name, failed }: { name: string; failed: boolean }) {
    const asks = failed
        ? [
              ['Fix what failed', `fix ${name}`],
              ['Explain why', `explain why the checks of ${name} fail`],
          ]
        : [
              ['Explain it to me', `explain ${name}`],
              ['Find what the checks miss', `change ${name}: find what its checks miss, and add a quick one for it`],
              ['Make the checks quicker', `change ${name}: make its checks quicker without losing what they catch`],
          ];
    const [chosen, setChosen] = useState(0);
    const [, words] = asks[Math.min(chosen, asks.length - 1)];
    return (
        <div className="rounded-xl border border-rule p-3 sm:p-4">
            <div className="mb-3 flex flex-wrap items-center gap-2" role="group" aria-label="What to ask">
                <Logo service="claude" name="Claude Code" bare size="size-5" />
                {asks.map(([label], index) => (
                    <button
                        key={label}
                        type="button"
                        aria-pressed={index === chosen}
                        onClick={() => setChosen(index)}
                        className={`min-h-10 rounded-lg border px-3 text-sm ${
                            index === chosen
                                ? 'border-sign bg-tint font-medium text-sign'
                                : 'border-rule bg-white hover:bg-paper'
                        }`}
                    >
                        {label}
                    </button>
                ))}
            </div>
            <CommandBox command={`/add-to-tollgate ${words}`} />
            <p className="mt-2 text-xs text-muted">
                Paste it into Claude Code where your projects are. If it changes something, Tollgate tries it again and
                you see it here.
            </p>
        </div>
    );
}

/** Takes a suggestion off the page. Claude Code can make it again. */
function Leave({ id, name }: { id: number; name: string }) {
    return (
        <button
            type="button"
            onClick={() => router.delete(`/project-suggestions/${id}`, { preserveScroll: true })}
            aria-label={`Don’t add ${name}`}
            className="min-h-10 rounded-lg px-3 text-sm font-medium text-muted hover:bg-paper hover:text-stop"
        >
            Don’t add it
        </button>
    );
}

/** Each check's command, with what came of it. */
function Checks({ suggestion: { checks, trial, proven } }: { suggestion: Suggestion }) {
    const own = new Set(checks.map(({ name }) => name));
    const others = trial?.checks.filter(({ name }) => !own.has(name)) ?? [];
    return (
        <div>
            <h4 className="mb-2 text-xs text-muted">Every change must pass</h4>
            <ul className="space-y-2">
                {checks.map((check) => (
                    <Check
                        key={check.name}
                        name={check.name}
                        command={check.command}
                        tried={trial?.checks.find((tried) => tried.name === check.name)}
                        proven={proven}
                    />
                ))}
                {others.map((tried) => (
                    <Check key={tried.name} name={tried.name} tried={tried} proven={proven} />
                ))}
            </ul>
        </div>
    );
}

function Check({
    name,
    command,
    tried,
    proven,
}: {
    name: string;
    /** Missing for a check from the rules for every project. */
    command?: string;
    tried?: TriedCheck;
    proven: boolean;
}) {
    const good = tried?.came_to === 'passed';
    // It may stand beside one that does notice.
    const harmless = proven && tried?.came_to === 'proves_nothing';
    const look = good ? 'text-sign' : !tried ? 'text-muted' : harmless ? 'text-ink' : 'text-stop';
    return (
        <li className={`rounded-lg border p-3 ${harmless ? 'border-amber bg-amber/10' : 'border-rule'}`}>
            <p className="flex flex-wrap items-center gap-2 text-sm">
                <Icon name={good ? 'check' : tried ? 'warning' : 'waiting'} className={`size-4 shrink-0 ${look}`} />
                <span className="font-medium break-words">{name}</span>
                {tried && (
                    <span className={good ? 'text-muted' : look}>
                        {came[tried.came_to]}
                        {tried.came_to !== 'proves_nothing' && ` in ${time(tried.seconds)}`}
                    </span>
                )}
            </p>
            {command ? (
                <code className="mt-1 block font-mono text-xs break-words whitespace-pre-wrap text-muted">
                    {command}
                </code>
            ) : (
                <p className="mt-1 text-xs text-muted">From your rules for every project.</p>
            )}
            {tried?.printed && <Failure title="What it printed" printed={tried.printed} />}
        </li>
    );
}

function Failure({ title, printed }: { title: string; printed: string }) {
    if (!printed) return <p className="text-sm break-words text-stop">{title}</p>;
    return (
        <details className="mt-2 text-sm">
            <summary className="cursor-pointer break-words text-stop">{title}</summary>
            <pre className="mt-2 max-h-72 overflow-auto rounded-lg bg-ink p-3 font-mono text-xs whitespace-pre-wrap text-white">
                {printed}
            </pre>
        </details>
    );
}

function Fact({ icon, label, children }: { icon: IconName; label: string; children: ReactNode }) {
    return (
        <div className="flex min-w-0 gap-2">
            <Icon name={icon} className="mt-0.5 size-4 shrink-0 text-sign" />
            <div className="min-w-0 flex-1">
                <dt className="text-xs text-muted">{label}</dt>
                <dd className="mt-0.5">{children}</dd>
            </div>
        </div>
    );
}

function Patterns({ patterns, none }: { patterns: string[]; none?: string }) {
    if (patterns.length === 0) return <span className="text-muted">{none}</span>;
    return (
        <ul className="flex flex-wrap gap-1">
            {patterns.map((pattern) => (
                <li key={pattern} className="rounded bg-tint px-1.5 py-0.5 font-mono text-xs break-all">
                    {pattern}
                </li>
            ))}
        </ul>
    );
}

const placeKey = ({ host, integration_id: account }: Suggestion['places'][number]) => `${host}-${account ?? ''}`;

/** Where its changes go, and the button that adds it. */
function Add({ suggestion: { id, name, seen, places } }: { suggestion: Suggestion }) {
    const open = places.filter((place) => place.connected);
    // By what it is, since connecting an account elsewhere changes the list under it.
    const [picked, setPicked] = useState(() => placeKey(open[0]));
    const chosen = open.find((place) => placeKey(place) === picked) ?? open[0];
    const { host, integration_id: account } = chosen;
    const several = open.filter((place) => place.integration_id !== undefined).length > 1;
    const closed = places.find((place) => !place.connected);
    return (
        <Form
            action={`/project-suggestions/${id}/project`}
            method="post"
            options={{ preserveScroll: true }}
            className="border-t border-rule pt-4"
        >
            {({ errors, processing }) => (
                <>
                    <input type="hidden" name="seen" value={seen} />
                    <input type="hidden" name="host" value={host} />
                    {account !== undefined && <input type="hidden" name="integration_id" value={account} />}
                    <fieldset>
                        <legend className="mb-2 text-sm font-medium">Where do approved changes go?</legend>
                        <div className="grid gap-2 sm:grid-cols-2">
                            {open.map((place) => (
                                <label
                                    key={placeKey(place)}
                                    className={`flex cursor-pointer items-start gap-2.5 rounded-lg border p-3 text-sm ${place === chosen ? 'border-sign bg-tint' : 'border-rule hover:bg-paper'}`}
                                >
                                    <input
                                        type="radio"
                                        checked={place === chosen}
                                        onChange={() => setPicked(placeKey(place))}
                                        className="mt-1 accent-sign"
                                    />
                                    <Place place={place} named={several} />
                                </label>
                            ))}
                            {closed && (
                                <div className="flex items-start gap-2.5 rounded-lg border border-dashed border-rule p-3 text-sm">
                                    <Place place={closed}>
                                        <Link href="/integrations" className="text-sign hover:underline">
                                            Connect {hostNames[closed.host]} first
                                        </Link>
                                    </Place>
                                </div>
                            )}
                        </div>
                    </fieldset>
                    {Object.values(errors).map((message) => (
                        <p key={String(message)} role="alert" className="mt-2 text-sm text-stop">
                            {String(message)}
                        </p>
                    ))}
                    <p className="mt-4 mb-3 text-xs text-muted">
                        What you read here becomes its rules at once, approved by you. No agent starts by itself.
                    </p>
                    <div className="flex flex-wrap items-center gap-2">
                        <button
                            type="submit"
                            disabled={processing}
                            className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60"
                        >
                            <Icon name="plus" />
                            Add this project
                        </button>
                        <Leave id={id} name={name} />
                    </div>
                </>
            )}
        </Form>
    );
}

function Place({
    place: { host, repo, account },
    named = false,
    children,
}: {
    place: Suggestion['places'][number];
    /** Whether it says which account it goes through. */
    named?: boolean;
    children?: ReactNode;
}) {
    const here = host === 'local';
    return (
        <span className="min-w-0">
            <span className="flex items-center gap-1.5 font-medium">
                {here ? (
                    <Icon name="folder" className="size-4" />
                ) : (
                    <Logo service={host} name={hostNames[host]} bare size="size-4" />
                )}
                {here ? 'Stay on this computer' : `Pull requests on ${hostNames[host]}`}
            </span>
            <span className="block text-xs break-words text-muted">
                {here ? 'You put each one in the folder with one command.' : repo}
                {named && account && `, as ${account}`}
            </span>
            {children && <span className="block text-xs">{children}</span>}
        </span>
    );
}
