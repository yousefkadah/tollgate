import { Link, router, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import type { Project, SharedProps } from '../../types';
import { Icon } from '../icons';
import { services } from '../integrations/services';
import { Logo } from '../logos';
import { ago } from '../progress';
import { kindPaths, wayOut } from '../proposals';
import { about } from './choice';
import { input } from './fields';
import {
    type Asked,
    type Heard,
    type Hears,
    type Listed,
    type Source,
    found,
    heardAt,
    isNamesake,
    isSource,
    nextStep,
    told,
} from './hears';

/** More than this many places get a field to find one. */
const MANY = 8;

const strong =
    'inline-flex min-h-10 items-center gap-2 rounded-lg bg-sign px-4 text-sm font-medium text-white hover:bg-sign-deep disabled:opacity-60';
const plain = 'text-sm text-sign hover:underline';

/** What a project hears from about what went wrong in production, and the next step until Tollgate proposes a fix. */
export default function Signals({
    project,
    hears,
    listed,
}: {
    project: Project;
    hears: Hears;
    /** What the service lists that someone is choosing from, once it was asked. */
    listed: Listed | undefined;
}) {
    const { url, props } = usePage<SharedProps>();
    const [choosing, setChoosing] = useState<Source | null>(() => {
        const wanted = new URLSearchParams(url.split(/[?#]/)[1]).get('signals');
        return isSource(wanted) ? wanted : null;
    });
    // What the last press here led to is said here too: the top of the page may be out of sight.
    const [pressed, setPressed] = useState<Source | 'look' | null>(null);
    const said = (by: Source | 'look') => (pressed === by ? props.status : null);
    const near = hears.sources.filter((one) => one.connected || one.place !== null);
    const absent = hears.sources.filter((one) => !near.includes(one));
    const listening = near.filter((heard) => nextStep(heard) === 'listens');
    const { looked } = hears;
    // One that listens only since then wasn't read, and one with a problem says so itself.
    const well = looked !== null && listening.every(({ source }) => looked.read.includes(source));
    const signals = `/projects/${project.id}/signals`;
    return (
        <section
            id="signals"
            className="scroll-mt-20 rounded-xl border border-rule bg-white p-5 shadow-sm lg:scroll-mt-6"
        >
            <h2 className="font-semibold">What it hears from production</h2>
            <p className="mt-1 text-sm text-muted">
                Tollgate reads what went wrong there and proposes a fix for next time. A person reads each proposal and
                starts it.
            </p>
            {near.length > 0 && (
                <ul className="mt-2 divide-y divide-rule">
                    {near.map((heard) => (
                        <Row
                            key={heard.source}
                            project={project}
                            heard={heard}
                            ruleSet={hears.rule_set}
                            unread={looked?.unread.includes(heard.source) ? ago(looked.at) : null}
                            said={said(heard.source)}
                            choosing={choosing === heard.source && heard.connected}
                            listed={listed?.source === heard.source ? listed : undefined}
                            choose={(open) => setChoosing(open ? heard.source : null)}
                            done={() => {
                                setChoosing(null);
                                setPressed(heard.source);
                            }}
                        />
                    ))}
                </ul>
            )}
            {listening.length > 0 && (
                <div className="mt-1 flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-rule pt-4">
                    <button
                        type="button"
                        onClick={() =>
                            router.post(
                                `${signals}/checks`,
                                {},
                                { preserveScroll: true, onSuccess: () => setPressed('look') },
                            )
                        }
                        className="inline-flex min-h-10 items-center gap-2 rounded-lg border border-rule px-4 text-sm font-medium hover:border-sign hover:text-sign"
                    >
                        <Icon name="retry" />
                        Look now
                    </button>
                    <p role="status" className="min-w-0 flex-1 basis-40 text-sm text-muted">
                        {said('look') ??
                            (well
                                ? `Tollgate looked ${ago(looked.at)}, and looks by itself every hour.`
                                : 'Tollgate looks by itself every hour.')}
                    </p>
                </div>
            )}
            {absent.length > 0 && (
                <Absent
                    organization={project.organization_id}
                    sources={absent.map((one) => one.source)}
                    alone={near.length === 0}
                />
            )}
        </section>
    );
}

/** Where someone connects `source` for the organization the project is in. */
const connecting = (organization: number, source: Source) =>
    `/integrations?organization=${organization}&connect=${source}`;

/** The services nobody connected yet. */
function Absent({ organization, sources, alone }: { organization: number; sources: Source[]; alone: boolean }) {
    return (
        <div className={`flex flex-wrap gap-2 ${alone ? 'mt-4' : 'mt-4 border-t border-rule pt-4'}`}>
            {sources.map((source) => (
                <Link
                    key={source}
                    href={connecting(organization, source)}
                    className="flex min-h-10 items-center gap-2 rounded-lg border border-dashed border-muted/50 px-3 text-sm hover:border-solid hover:border-sign hover:text-sign"
                >
                    <Logo service={source} name="" bare size="size-5" />
                    Connect {services[source].name}
                </Link>
            ))}
        </div>
    );
}

function Row({
    project,
    heard,
    ruleSet,
    unread,
    said,
    choosing,
    listed,
    choose,
    done,
}: {
    project: Project;
    heard: Heard;
    ruleSet: number | null;
    /** How long ago the last look was, if something couldn't be read then. */
    unread: string | null;
    /** What just came of a press here. */
    said: string | null;
    choosing: boolean;
    listed: Listed | undefined;
    /** Opens or closes what there is to choose from. */
    choose: (open: boolean) => void;
    /** Called once a press here changed something. */
    done: () => void;
}) {
    const { source, connected, place, called, rules, waiting } = heard;
    const { name } = services[source];
    const step = nextStep(heard);
    const problem =
        heard.problem ??
        (step === 'listens' && unread !== null
            ? `${name} couldn’t be read in full ${unread}, so something may be missing. Look again, or connect it again if that doesn’t help.`
            : null);
    const version = rules.version && `Version ${rules.version.number} of your rules`;
    const inTheWay = version
        ? `${version} asks for it, but something would still be in the way.`
        : 'Your rules ask for it, but something is in the way.';
    const missing: Partial<Record<typeof step, string>> = {
        mend: 'The rules of this project can’t be read, so nothing is proposed.',
        ask: 'Until your rules ask for it, Tollgate proposes nothing.',
        approve: `${version} asks for it. Tollgate begins once it is approved.`,
        clear: [inTheWay, ...rules.blocked.map(({ says }) => says)].join(' '),
    };
    const news = problem ? '' : [said, missing[step]].filter(Boolean).join(' ');
    const row = useRef<HTMLLIElement>(null);
    const opener = useRef<HTMLButtonElement>(null);
    const chose = useRef(choosing);
    // Whoever had the list open goes on where it was opened. It may have been longer than the
    // screen, and what came of it is above.
    useEffect(() => {
        if (chose.current && !choosing) {
            row.current?.scrollIntoView({ block: 'nearest' });
            opener.current?.focus({ preventScroll: true });
        }
        chose.current = choosing;
    }, [choosing]);
    const read = waiting === 1 ? 'Read 1 proposal' : `Read ${waiting} proposals`;
    const proposals = about('/improvements', project.id);
    const cleared = rules.blocked.length > 0 ? wayOut(rules.blocked[0]) : null;
    const again = (
        <Link href={connecting(project.organization_id, source)} className={strong}>
            <Icon name="integrations" />
            {step === 'connect' ? `Connect ${name}` : 'Connect it again'}
        </Link>
    );
    const next: Record<typeof step, ReactNode> = {
        connect: again,
        reconnect: again,
        choose: (
            <button ref={opener} type="button" onClick={() => choose(true)} className={strong}>
                Choose the {heardAt[source].place}
            </button>
        ),
        mend: (
            <Link href="/rule-sets" className={strong}>
                <Icon name="rules" />
                Look at the rules
            </Link>
        ),
        ask: (
            <Link href={asking(ruleSet, source)} className={strong}>
                <Icon name="rules" />
                Ask for it in the rules
            </Link>
        ),
        approve: (
            <Link href={`/rule-versions/${rules.version?.id}`} className={strong}>
                <Icon name="rules" />
                Read version {rules.version?.number}
            </Link>
        ),
        clear: cleared && (
            <Link href={cleared.href} className={strong}>
                <Icon name="rules" />
                {cleared.text}
            </Link>
        ),
        listens: waiting > 0 && (
            <Link href={proposals} className={strong}>
                <Icon name="proposals" />
                {read}
            </Link>
        ),
    };
    return (
        <li ref={row} className="scroll-mt-16 py-5 lg:scroll-mt-2">
            <div className="flex items-start gap-3">
                <Logo service={source} name={name} size="size-11" />
                <div className="min-w-0 flex-1">
                    <h3 className="font-semibold">
                        {name}
                        {place !== null && (
                            <span title={place} className="font-normal [overflow-wrap:anywhere] text-muted">
                                {' '}
                                {called ?? place}
                            </span>
                        )}
                    </h3>
                    <p className="text-sm text-muted">{heardAt[source].leads}</p>
                </div>
            </div>
            <Stops
                stops={[
                    [connected && !heard.problem, 'Connected', 'Connection'],
                    [place !== null, `${heardAt[source].place} chosen`, heardAt[source].place],
                    [rules.state === 'open', 'Your rules ask for it', 'Your rules'],
                ]}
            />
            {problem && (
                <p role="alert" className="mt-4 text-sm text-stop">
                    {problem}
                </p>
            )}
            {/* Always here, so that what comes of a press is read out. */}
            <p role="status" className={news && !choosing ? 'mt-4 text-sm' : 'sr-only'}>
                {!choosing && news}
            </p>
            {step === 'listens' && !choosing && <More rules={rules} asking={asking(ruleSet, source)} />}
            {choosing ? (
                <Choose
                    project={project}
                    source={source}
                    current={place}
                    listed={listed}
                    done={done}
                    close={() => choose(false)}
                />
            ) : (
                <div className="mt-4 flex flex-wrap items-center gap-x-5 gap-y-3 empty:hidden">
                    {next[step]}
                    {place !== null && (
                        <>
                            {waiting > 0 && step !== 'listens' && (
                                <Link href={proposals} className={plain}>
                                    {read}
                                </Link>
                            )}
                            {connected && (
                                <button ref={opener} type="button" onClick={() => choose(true)} className={plain}>
                                    Choose another {heardAt[source].place}
                                </button>
                            )}
                            <button
                                type="button"
                                onClick={() =>
                                    router.delete(`/projects/${project.id}/signals/${source}`, {
                                        preserveScroll: true,
                                        onSuccess: done,
                                    })
                                }
                                className="text-sm text-muted hover:text-stop"
                            >
                                Stop hearing from it
                            </button>
                        </>
                    )}
                </div>
            )}
        </li>
    );
}

/** Where someone has the rules ask for what `source` leads to. */
const asking = (ruleSet: number | null, source: Source) =>
    ruleSet === null ? '/rule-sets' : `/rule-sets/${ruleSet}/versions/create?turn_on=${source}`;

/** What else a service could lead to, once it leads to something. */
function More({ rules: { version, missing, blocked }, asking }: { rules: Asked; asking: string }) {
    const more = blocked.map((one) => ({ says: one.says, ...wayOut(one) }));
    if (missing.length > 0) {
        const kinds = missing.map((kind) => kindPaths[kind]).join(' or ');
        more.push({ says: `Your rules don’t ask for ${kinds}.`, href: asking, text: 'Ask for them too' });
    }
    if (version) {
        const says = `Version ${version.number} of your rules asks for more from here, and waits for approval.`;
        more.push({ says, href: `/rule-versions/${version.id}`, text: `Read version ${version.number}` });
    }
    return (
        <ul className="mt-4 space-y-1.5 text-sm text-muted empty:hidden">
            {more.map(({ says, href, text }) => (
                <li key={says}>
                    {says}{' '}
                    <Link href={href} className="whitespace-nowrap text-sign hover:underline">
                        {text}
                    </Link>
                </li>
            ))}
        </ul>
    );
}

/**
 * The way from a service to its first proposal, as stops on a road: whether each is reached, and what it
 * is called once it is and before. The first one that isn't is next.
 */
function Stops({ stops }: { stops: [boolean, string, string][] }) {
    const next = stops.findIndex(([reached]) => !reached);
    return (
        <ol className="mt-4 grid grid-cols-3">
            {stops.map(([reached, done, name], index) => (
                <li key={name} className="relative pr-2">
                    {index < stops.length - 1 && (
                        <span
                            aria-hidden="true"
                            className={`absolute top-2.5 right-0 left-5 h-1 -translate-y-1/2 ${reached && (next === -1 || index < next) ? 'bg-sign' : 'bg-rule'}`}
                        />
                    )}
                    <span
                        aria-hidden="true"
                        className={`relative grid size-5 place-items-center rounded-full ${
                            reached
                                ? 'bg-sign text-white'
                                : index === next
                                  ? 'border-2 border-amber bg-white'
                                  : 'border-2 border-rule bg-white'
                        }`}
                    >
                        {reached && <Icon name="check" className="size-3" />}
                    </span>
                    <span
                        className={`mt-1.5 block text-xs first-letter:uppercase ${index === next ? 'font-medium text-ink' : 'text-muted'}`}
                    >
                        {reached ? done : name}
                        <span className="sr-only">{reached ? ': done' : index === next ? ': next' : ': not yet'}</span>
                    </span>
                </li>
            ))}
        </ol>
    );
}

/** What the service lists, for a person to press the one that is the project's own. */
function Choose({
    project,
    source,
    current,
    listed,
    done,
    close,
}: {
    project: Project;
    source: Source;
    current: string | null;
    listed: Listed | undefined;
    done: () => void;
    close: () => void;
}) {
    // Kept here: after each press the page comes without the list, and the service isn't asked again for it.
    const [kept, setKept] = useState(listed);
    if (listed && listed !== kept) setKept(listed);
    const [refused, setRefused] = useState<string>();
    const [text, setText] = useState('');
    const { name } = services[source];
    const asked = kept !== undefined;
    const ask = () => router.reload({ only: ['offered'], data: { signals: source } });
    useEffect(() => {
        if (!asked) router.reload({ only: ['offered'], data: { signals: source } });
    }, [asked, source]);
    const box = useRef<HTMLDivElement>(null);
    // Whoever opened it goes on in it: first at its question, then at what there is to press.
    useEffect(() => box.current?.focus({ preventScroll: true }), []);
    useEffect(() => {
        if (!asked || !box.current?.contains(document.activeElement)) return;
        const at = (what: string) => box.current?.querySelector<HTMLElement>(what);
        // On a touch screen the field would bring up a keyboard, over the list.
        const field = window.matchMedia('(pointer: coarse)').matches ? null : at('input');
        (field ?? at('[aria-current]') ?? at('button'))?.focus();
    }, [asked]);
    const shown = found(kept?.places ?? [], text, project);
    const wrong = refused ?? kept?.problem;
    const choose = (place: string) =>
        router.put(
            `/projects/${project.id}/signals/${source}`,
            { place },
            {
                preserveScroll: true,
                onStart: () => setRefused(undefined),
                onSuccess: done,
                onError: (errors) => setRefused(errors.place),
            },
        );
    return (
        <div
            ref={box}
            role="group"
            tabIndex={-1}
            aria-label={heardAt[source].which(project.name)}
            className="mt-4 rounded-xl bg-paper p-4 outline-none"
        >
            <p className="text-sm font-medium [overflow-wrap:anywhere]">{heardAt[source].which(project.name)}</p>
            {wrong && (
                <p role="alert" className="mt-2 text-sm text-stop">
                    {wrong}
                </p>
            )}
            {!asked && (
                <p role="status" className="mt-3 flex items-center gap-2 text-sm text-muted">
                    <span className="size-4 animate-spin rounded-full border-2 border-sign/30 border-t-sign motion-reduce:animate-none" />
                    Asking {name}
                </p>
            )}
            {asked && kept.places.length > MANY && (
                <input
                    type="search"
                    value={text}
                    onChange={(event) => setText(event.target.value)}
                    aria-label={`Find a ${heardAt[source].place}`}
                    placeholder={`Find a ${heardAt[source].place}`}
                    autoComplete="off"
                    className={`${input} mt-3 bg-white text-sm`}
                />
            )}
            {asked && !kept.problem && shown.length === 0 && (
                <p className="mt-3 text-sm text-muted">
                    {text ? 'None is called that.' : `${name} lists nothing for the account it is connected with.`}
                </p>
            )}
            {shown.length > 0 && (
                <ul className="mt-3 grid max-h-96 gap-2 overflow-y-auto sm:grid-cols-2">
                    {shown.map((place) => (
                        <Option
                            key={place.id}
                            name={place.name}
                            id={told(place, kept?.places ?? [], source)}
                            namesake={isNamesake(place, project)}
                            current={place.id === current}
                            choose={() => choose(place.id)}
                        />
                    ))}
                </ul>
            )}
            <div className="mt-4 flex gap-5">
                {kept?.problem && (
                    <button type="button" onClick={ask} className={plain}>
                        Ask again
                    </button>
                )}
                <button type="button" onClick={close} className="text-sm text-muted hover:text-ink">
                    Cancel
                </button>
            </div>
        </div>
    );
}

function Option({
    name,
    id,
    namesake,
    current,
    choose,
}: {
    name: string;
    /** Where the name alone doesn't say which one it is. */
    id: string | null;
    namesake: boolean;
    current: boolean;
    choose: () => void;
}) {
    return (
        <li>
            <button
                type="button"
                onClick={choose}
                aria-current={current || undefined}
                className={`flex h-full min-h-11 w-full items-center justify-between gap-3 rounded-lg border bg-white px-3 py-2 text-left text-sm hover:border-sign ${namesake || current ? 'border-sign' : 'border-rule'}`}
            >
                <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                    <span className="block font-medium">{name}</span>
                    {id && <span className="block text-xs text-muted">{id}</span>}
                </span>
                {(current || namesake) && (
                    <span className="shrink-0 text-xs font-medium text-sign">{current ? 'Now' : 'Same name'}</span>
                )}
            </button>
        </li>
    );
}
