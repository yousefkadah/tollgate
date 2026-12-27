import { usePoll } from '@inertiajs/react';
import { type ReactNode, useEffect, useState } from 'react';

import CommandBox from '../CommandBox';
import { Text } from '../changes/Text';
import { brief } from '../checks/words';
import { Icon, type IconName } from '../icons';
import { Logo } from '../logos';
import { Stepper, ago } from '../progress';
import { useWhenBack } from '../whenBack';
import {
    type Making,
    type Proof,
    type Row,
    type RunProof,
    type Thing,
    type Tone,
    type Tried,
    example,
    headline,
    rows,
    sorted,
    stages,
    took,
    verdict,
} from './words';

const REFRESH_MS = 3000;
const part = { only: ['proof'] };

/**
 * The bug on the code before a run's change, and what became of it with the change: the same steps
 * ran on both. It also shows how far one is that is being made, and how to get one.
 */
export function BeforeAndAfter({ proof, live }: { proof: RunProof; live: boolean }) {
    const { stands, another, making, command } = proof;
    const { start, stop } = usePoll(REFRESH_MS, part, { autoStart: false });
    const alone = making !== null && !live;
    useEffect(() => {
        if (alone) start();
        else stop();
        return stop;
    }, [alone, start, stop]);
    useWhenBack(command !== null && making === null, part);
    return (
        <div id="proof" className="scroll-mt-20 space-y-3">
            {making && <UnderWay making={making} />}
            {stands && <Result proof={stands} another={another} command={command} />}
            {!making && !stands && command && <Offer command={command} sure={proof.reads_like_a_bug} />}
        </div>
    );
}

function UnderWay({ making }: { making: Making }) {
    return (
        <section
            aria-label="A proof is being made"
            className="rounded-xl border border-live/50 bg-white p-4 shadow-sm sm:px-5"
        >
            <div className="mb-4 flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1">
                <h3 className="font-semibold">{headline(making)}</h3>
                <p className="text-sm text-muted tabular-nums">{brief(making.seconds)} so far</p>
            </div>
            <Stepper items={stages(making)} />
            <p className="mt-4 text-sm text-muted">
                Claude never sees the change. This takes a few minutes, and you don’t have to wait for it.
            </p>
        </section>
    );
}

const tones: Record<Tone, { border: string; head: string; badge: string; icon: IconName }> = {
    good: { border: 'border-sign/40', head: 'bg-tint/60', badge: 'bg-sign text-white', icon: 'check' },
    bad: { border: 'border-stop/50', head: 'bg-stop/10', badge: 'bg-stop text-white', icon: 'close' },
    warn: { border: 'border-amber/70', head: 'bg-amber/10', badge: 'bg-amber text-ink', icon: 'warning' },
    quiet: { border: 'border-rule', head: 'bg-paper/60', badge: 'bg-rule text-ink', icon: 'minus' },
};

function Result({ proof, another, command }: { proof: Proof; another: Proof | null; command: string | null }) {
    const said = verdict(proof);
    const { border, head, badge, icon } = tones[said.tone];
    const { script } = proof;
    return (
        <article className={`overflow-hidden rounded-xl border bg-white text-sm shadow-sm ${border}`}>
            <header className={`flex items-start gap-3 px-4 py-3 ${head}`}>
                <span className={`flex size-9 shrink-0 items-center justify-center rounded-full ${badge}`}>
                    <Icon name={icon} className="size-5" />
                </span>
                <div className="min-w-0">
                    <h3 className="text-base font-semibold">{said.title}</h3>
                    <p className="break-words">
                        <Text text={said.text} />
                    </p>
                </div>
            </header>
            {another && (
                <details className="group border-t border-rule bg-amber/10">
                    <summary className="flex min-h-10 cursor-pointer list-none items-start gap-2 px-4 py-2.5 hover:bg-amber/15 [&::-webkit-details-marker]:hidden">
                        <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                        <span>
                            Another proof of this same change says that the bug is{' '}
                            {another.verdict === 'gone' ? 'gone' : 'still there'}.{' '}
                            <span className="font-medium text-sign">See it</span>
                        </span>
                        <Icon
                            name="arrow"
                            className="mt-1 ml-auto size-3.5 shrink-0 text-sign transition-transform group-open:rotate-90"
                        />
                    </summary>
                    {/* Marked all along its side, so that nobody takes it for the one that stands. */}
                    <div className="mb-4 ml-4 border-y border-l-4 border-rule border-l-amber bg-white">
                        <p className="px-4 pt-3 font-semibold">
                            The other proof, {ago(another.at)}: {verdict(another).title.toLowerCase()}
                        </p>
                        <Steps proof={another} first />
                    </div>
                </details>
            )}
            <Steps proof={proof} />
            {command && (
                <Fold title={script ? 'Have another one made' : 'Have it tried again'}>
                    <p className="mb-2 text-muted">
                        Run this in your terminal. Another Claude writes steps of its own, on your plan. This one stays
                        in the run’s record.
                    </p>
                    <CommandBox command={command} />
                </Fold>
            )}
            <footer className="flex items-start gap-2 border-t border-rule bg-paper px-4 py-2 text-xs text-muted">
                <span className="mt-px shrink-0">
                    <Logo service="claude" name="Claude" bare size="size-3.5" />
                </span>
                <p>
                    Claude {script ? 'wrote the steps from' : 'read'} the task and the old code, {ago(proof.at)}. It
                    never saw the change.{' '}
                    {script &&
                        'The steps can be wrong, and on the new code they run what the change brings. So this counts for nothing in the approval. Read the lines too.'}
                </p>
            </footer>
        </article>
    );
}

/** What the steps of a proof tried, what came out on each, and the steps themselves. */
function Steps({ proof, first = false }: { proof: Proof; first?: boolean }) {
    const { before, after, shows, not_checked, script } = proof;
    const showed = before !== null && proof.verdict !== 'not_shown';
    return (
        <>
            {showed && (
                <div className={`px-4 pb-4 ${first ? 'pt-1' : 'border-t border-rule pt-3'}`}>
                    {shows && (
                        <p dir="auto" className="mb-3 break-words">
                            <Text text={shows} />
                        </p>
                    )}
                    <Lanes before={before} after={after} />
                </div>
            )}
            {proof.isolated === false && (
                <p className="flex items-start gap-2 border-t border-rule bg-amber/10 px-4 py-2.5">
                    <Icon name="warning" className="mt-0.5 size-4 shrink-0" />
                    The steps ran on the computer itself, without a sandbox around them.
                </p>
            )}
            {showed && not_checked && (
                <p className="border-t border-rule px-4 py-2.5 break-words">
                    <span className="font-medium">What the steps don’t check:</span>{' '}
                    <bdi>
                        <Text text={not_checked} />
                    </bdi>
                </p>
            )}
            {script && (
                <Fold title="Read the steps">
                    <Printed text={script} />
                </Fold>
            )}
            {before && (
                <Fold title="All they printed">
                    <h4 className="mb-1 font-medium">Old code, {took(before.seconds)}</h4>
                    <Printed text={before.printed} />
                    {after && (
                        <>
                            <h4 className="mt-3 mb-1 font-medium">New code, {took(after.seconds)}</h4>
                            <Printed text={after.printed} />
                        </>
                    )}
                </Fold>
            )}
        </>
    );
}

const ends: Record<Tried['came'], { says: string; look: string }> = {
    bug: { says: 'The bug shows', look: 'bg-stop text-white' },
    right: { says: 'All right', look: 'bg-sign text-white' },
    cant_tell: { says: 'Can’t tell', look: 'bg-amber text-ink' },
};

/** What the steps got on each, one lane beside the other. */
function Lanes({ before, after }: { before: Tried; after: Tried | null }) {
    const { shown, right } = sorted(rows(before.things, after?.things ?? []));
    const more = Math.max(before.left_out, after?.left_out ?? 0);
    const [all, setAll] = useState(false);
    return (
        <div className="@container">
            <table className="block w-full @xl:-mx-1.5 @xl:table @xl:w-[calc(100%+0.75rem)] @xl:table-fixed @xl:border-separate @xl:border-spacing-1.5">
                <thead className="block @xl:table-header-group">
                    <tr className="grid grid-cols-2 gap-1.5 @xl:table-row">
                        <th scope="col" className="hidden w-[34%] @xl:table-cell">
                            <span className="sr-only">What the steps did</span>
                        </th>
                        <LaneHead title="Old code" came={before.came} />
                        <LaneHead title="New code" came={after?.came ?? null} />
                    </tr>
                </thead>
                <tbody className="block @xl:table-row-group">
                    {[...shown, ...(all ? right : [])].map((row, index) => (
                        <Tested key={index} row={row} />
                    ))}
                </tbody>
            </table>
            {right.length > 0 && !all && (
                <button
                    type="button"
                    onClick={() => setAll(true)}
                    className="mt-2 flex min-h-9 items-center gap-1.5 text-sign hover:underline"
                >
                    <Icon name="check" className="size-4" />
                    {right.length} more came out right on both
                </button>
            )}
            {more > 0 && (
                <p className="mt-2 text-muted">
                    {more} more {more === 1 ? 'thing doesn’t' : 'things don’t'} fit here. Look under “All they printed”.
                </p>
            )}
        </div>
    );
}

function LaneHead({ title, came }: { title: string; came: Tried['came'] | null }) {
    return (
        <th scope="col" className="block min-w-0 pb-1.5 text-left align-bottom font-normal @xl:table-cell @xl:pb-0">
            <span className="flex flex-col items-start gap-x-2 gap-y-1 @xl:flex-row @xl:items-center">
                <span className="font-semibold">{title}</span>
                {came && (
                    <span className={`rounded-full px-2 py-0.5 text-xs font-medium ${ends[came].look}`}>
                        {ends[came].says}
                    </span>
                )}
            </span>
        </th>
    );
}

function Tested({ row }: { row: Row }) {
    const thing = row.old ?? row.new;
    if (!thing) return null;
    const renamed = row.old && row.new && row.old.did !== row.new.did ? row.new.did : null;
    return (
        <tr className="grid grid-cols-2 gap-x-1.5 gap-y-1 border-t border-rule py-2.5 @xl:table-row">
            <th
                scope="row"
                className="col-span-2 block min-w-0 pb-0.5 text-left align-top font-normal @xl:table-cell @xl:border-t @xl:border-rule @xl:py-2"
            >
                <Words text={thing.did} className="font-medium" />
                {thing.should && (
                    <div className="mt-0.5 text-muted">
                        Should be: <Words text={thing.should} inline />
                    </div>
                )}
            </th>
            <Got thing={row.old} />
            <Got thing={row.new} did={renamed} />
        </tr>
    );
}

const marks = {
    right: { box: 'bg-tint/70', circle: 'bg-sign text-white', icon: 'check', says: 'Right' },
    wrong: { box: 'bg-stop/10', circle: 'bg-stop text-white', icon: 'close', says: 'Wrong' },
    unsaid: { box: 'bg-amber/15', circle: 'bg-amber text-ink', icon: 'minus', says: 'Not said whether it is right' },
} satisfies Record<string, { box: string; circle: string; icon: IconName; says: string }>;

/** What came out on one of the two. `did` is there when the steps called it something else. */
function Got({ thing, did = null }: { thing: Thing | null; did?: string | null }) {
    if (!thing) {
        return (
            <td className="block min-w-0 rounded-lg border border-dashed border-rule px-2.5 py-2 align-top text-muted @xl:table-cell">
                Not tried
            </td>
        );
    }
    const { box, circle, icon, says } = marks[thing.right === null ? 'unsaid' : thing.right ? 'right' : 'wrong'];
    return (
        <td className={`block min-w-0 rounded-lg px-2.5 py-2 text-left align-top @xl:table-cell ${box}`}>
            <div className="flex items-start gap-2">
                <span className={`mt-px flex size-5 shrink-0 items-center justify-center rounded-full ${circle}`}>
                    <Icon name={icon} className="size-3.5" />
                    <span className="sr-only">{says}:</span>
                </span>
                <div className="min-w-0 flex-1">
                    {did && (
                        <div className="text-xs text-muted">
                            <Words text={did} />
                        </div>
                    )}
                    {thing.got ? <Words text={thing.got} /> : <span className="text-muted">Nothing said</span>}
                </div>
            </div>
        </td>
    );
}

/** How much of a text shows at first, in characters. */
const SHORT = 180;

/** The steps' own words, in whatever language and direction they are. */
function Words({ text, className = '', inline = false }: { text: string; className?: string; inline?: boolean }) {
    const [whole, setWhole] = useState(false);
    const long = text.length > SHORT + 40 && !whole;
    const Tag = inline ? 'bdi' : 'div';
    return (
        <Tag dir="auto" className={`break-words ${className}`}>
            <Text text={long ? `${text.slice(0, SHORT).trimEnd()}…` : text} />
            {long && (
                <button
                    type="button"
                    onClick={() => setWhole(true)}
                    className="ml-1 font-normal text-sign hover:underline"
                >
                    Show all
                </button>
            )}
        </Tag>
    );
}

function Fold({ title, children }: { title: string; children: ReactNode }) {
    return (
        <details className="group/fold border-t border-rule">
            <summary className="flex min-h-10 cursor-pointer list-none items-center gap-2 px-4 py-2 font-medium text-sign hover:bg-paper/60 [&::-webkit-details-marker]:hidden">
                <Icon name="arrow" className="size-3.5 transition-transform group-open/fold:rotate-90" />
                {title}
            </summary>
            <div className="px-4 pb-4">{children}</div>
        </details>
    );
}

/** Text that a program or an agent wrote, as it is. */
function Printed({ text }: { text: string }) {
    if (!text.trim()) return <p className="text-muted">Nothing.</p>;
    return (
        <pre className="max-h-96 overflow-auto rounded-lg border border-rule bg-paper/50 p-3 font-mono text-xs break-words whitespace-pre-wrap">
            <Text text={text} />
        </pre>
    );
}

/** How to have a proof made. It stays small if the task isn't `sure` to be about a bug. */
function Offer({ command, sure }: { command: string; sure: boolean }) {
    const about = (
        <div className="grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1fr)_21rem]">
            <div>
                <p className="mb-3 text-muted">
                    Run this in your terminal. Another Claude reads the task and the old code, never the change, and
                    writes steps that show the bug. Tollgate runs the same steps on the old code and on the new, and you
                    see both here. It takes a few minutes and a little of your plan.
                </p>
                <CommandBox command={command} />
            </div>
            <figure className="rounded-xl border border-dashed border-rule p-3">
                <figcaption className="mb-2 text-xs text-muted">An example of what you get</figcaption>
                <Lanes before={example.old} after={example.new} />
            </figure>
        </div>
    );
    if (!sure) {
        return (
            <details className="group rounded-xl border border-rule bg-white text-sm shadow-sm">
                <summary className="flex min-h-11 cursor-pointer list-none items-center gap-2 px-4 py-2 font-medium [&::-webkit-details-marker]:hidden">
                    <Logo service="claude" name="Claude Code" bare size="size-4" />
                    Does this fix a bug? Have Claude show it on the old code and on the new
                    <Icon
                        name="arrow"
                        className="ml-auto size-3.5 shrink-0 transition-transform group-open:rotate-90"
                    />
                </summary>
                <div className="px-4 pb-4">{about}</div>
            </details>
        );
    }
    return (
        <section
            aria-labelledby="show-the-bug"
            className="rounded-xl border border-rule bg-white p-4 text-sm shadow-sm"
        >
            <h3 id="show-the-bug" className="mb-1 flex items-center gap-2 text-base font-medium">
                <Logo service="claude" name="Claude Code" bare size="size-5" />
                Is the bug really gone? Have Claude show it
            </h3>
            {about}
        </section>
    );
}
