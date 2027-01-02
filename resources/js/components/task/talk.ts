import type { Finding, Severity, TestsAlone } from '../../types';
import { hostNames } from '../map/LoopScene';
import type { Told } from '../map/story';
import { sentence, verdict } from '../proof/words';
import { standing } from '../security/types';
import type { Cast, Member } from './cast';
import type { Tale } from './moments';
import { type Figure, type FigureKey, figuresOf } from './road';

/** What somebody at the road told the next, once their work was done. */
export interface Message {
    key: string;
    by: FigureKey;
    from: string;
    to: string;
    says: string;
    /** Whether these are their own words. */
    own: boolean;
    bad?: boolean;
    /** Where the rest of it can be read on the run's page. */
    link?: { href: string; says: string };
}

type Said = Omit<Message, 'key'>;

/** Everything that was said on the way to a moment of the run, the newest first. */
export function messagesOf(told: Told, cast: Cast, tale: Tale, index: number): Message[] {
    const figures = figuresOf(told, cast);
    const all: { key: string; at: number; said: Said }[] = [];
    /** Somebody's words, at the moment their work is about. They have gone on once it is over. */
    const add = (key: string, moment: string, said: Said | null | false | undefined) => {
        const at = tale.moments.findIndex((one) => one.key === moment);
        if (said && at !== -1) all.push({ key, at, said });
    };
    const named = (key: FigureKey) => figures.find((figure) => figure.key === key)?.name ?? 'Tollgate';
    const first = named(figures[0].key);
    add('task', tale.moments[0].key, { ...asked(told), to: first });
    add('notes', tale.moments[0].key, notes(told, first));
    add('failed', tale.moments[0].key, failedBefore(told, named('coder')));
    planned(told, cast, named, figures, add);
    written(told, cast, named, add);
    checked(told, named, figures, add);
    for (const reader of cast.readers) {
        const moment = reader.role === 'proof' ? 'gate' : 'read';
        add(reader.key, moment, readerSays(reader, told, cast, named('person')));
    }
    decided(told, named, add);
    // What the task is at says what came of it so far.
    return all
        .filter(({ at, key }) => at < index || at === tale.here || key === 'task')
        .filter(({ at }) => at <= index)
        .map(({ key, said }) => ({ key, ...said }))
        .reverse();
}

type Add = (key: string, moment: string, said: Said | null | false | undefined) => void;
type Named = (key: FigureKey) => string;

const you = ({ requester }: Told) => (requester.you ? 'You' : requester.name);
/** Whoever decides about the change. */
const decides = ({ mayDecide }: Told) => (mayDecide ? 'You' : 'A person');

function asked(told: Told): Omit<Said, 'to'> {
    const by = { by: 'person' as const, own: true };
    return told.part
        ? { ...by, from: 'The team', says: told.part.task }
        : { ...by, from: you(told), says: told.run.ticket };
}

const notes = (told: Told, to: string): Said | null =>
    told.run.notes ? { by: 'person', from: decides(told), to, says: told.run.notes, own: true } : null;

const failedBefore = ({ run }: Told, to: string): Said | null =>
    run.failed_checks
        ? {
              by: 'tollgate',
              from: 'Tollgate',
              to,
              says: 'The checks failed the last time. Here is what they printed.',
              own: false,
              bad: true,
          }
        : null;

/** The lead's plan, and whoever started it. */
function planned(told: Told, cast: Cast, named: Named, figures: Figure[], add: Add) {
    const { team, run } = told;
    if (!cast.lead || !team) return;
    const next = named(figures[1].key);
    const reads = team.see_first ? you(told) : next;
    const plan = { by: 'lead' as const, from: named('lead'), to: reads };
    const link = { href: '#team', says: 'Read its plan' };
    if (team.failure) {
        add('plan', 'lead', { ...plan, says: `There is no plan. ${sentence(team.failure)}`, own: false, bad: true });
    } else if (team.plan) {
        const { summary, parts } = team.plan;
        const says = summary || `A plan for ${count(parts.length, 'agent')}.`;
        add('plan', 'lead', { ...plan, says, own: !!summary, link });
    }
    if (team.see_first && team.started_at) {
        const says = team.changed ? 'Changed the plan, and started it.' : 'Started the plan.';
        const from = you(told);
        add('start', 'plan', { by: 'person', from, to: next, says, own: false });
    }
    if (cast.lead.state === 'failed') {
        add('plan', 'lead', { ...plan, says: run.failure ?? 'It gave no plan.', own: false, bad: true });
    }
}

/** What each agent that writes said when it was done. */
function written(told: Told, cast: Cast, named: Named, add: Add) {
    const { run, team, said } = told;
    cast.crews.forEach((crew, index) => {
        const next = cast.crews[index + 1];
        const to = next ? named(next[0].role === 'tests' ? 'tests' : 'coder') : 'Tollgate';
        crew.forEach((member) => {
            const { key, role, part, state, why } = member;
            const by = role === 'tests' ? 'tests' : 'coder';
            // Several that do the same are told apart by their parts.
            const many = cast.crews.flat().filter((one) => one.role === role).length > 1;
            const from = many ? `Coder “${member.name}”` : named(by);
            const moment = `crew:${index}`;
            if (state === 'failed') {
                add(key, moment, {
                    by,
                    from,
                    to: 'Tollgate',
                    says: why ?? 'It didn’t work out.',
                    own: false,
                    bad: true,
                });
            }
            if (state === 'kept') {
                add(key, moment, { by, from, to, says: 'The tests of the last attempt still hold.', own: false });
            }
            if (state !== 'done') return;
            const words = part ? part.said : run.mode === 'analyze' ? run.findings : said;
            const link =
                part || !run.patch_hash
                    ? run.mode === 'analyze' && run.findings
                        ? { href: '#report', says: 'Read the report' }
                        : undefined
                    : { href: '#changes', says: 'Read its change' };
            add(key, moment, { by, from, to, says: words || made(member, told), own: !!words, link });
        });
        const tried = crew[0].role === 'tests' && team?.tests ? alone[team.tests.state] : undefined;
        if (tried) add('locked', 'lock', { by: 'tollgate', from: 'Tollgate', to, says: tried, own: false });
    });
}

/** What the checks said of the tests before there was any code. */
const alone: Partial<Record<TestsAlone['state'], string>> = {
    asks: 'Locked the tests. They fail without the code, as they should.',
    nothing: 'Locked the tests. They pass without the code already, so they prove nothing new.',
};

/** What an agent handed over that said nothing about it. */
function made({ part, role }: Member, { run }: Told): string {
    if (run.mode === 'analyze') return 'It read the code and changed nothing.';
    const files = part ? part.files : (run.changes?.length ?? null);
    if (files === 0) return 'Nothing had to change.';
    const what = files === null ? 'The change' : count(files, 'file');
    return role === 'tests' ? `${what} of tests.` : `${what}${files === null ? '' : ' changed'}.`;
}

/** What Tollgate says of the change: whether the rules let it through, and what the checks said. */
function checked({ run }: Told, named: Named, figures: Figure[], add: Add) {
    const next = figures[figures.findIndex(({ key }) => key === 'tollgate') + 1];
    const tollgate = { by: 'tollgate' as const, from: 'Tollgate', own: false };
    const broken = run.violations ?? [];
    if (broken.length > 0) {
        const more = broken.length > 2 ? ` And ${broken.length - 2} more.` : '';
        const says = `Your rules refuse it. ${broken.slice(0, 2).join('. ')}.${more}`;
        return add('rules', 'scope', { ...tollgate, to: named('person'), says, bad: true });
    }
    const checks = run.report?.checks ?? [];
    if (checks.length === 0) return;
    const failed = checks.filter(({ passed }) => !passed);
    const link = { href: '#checks', says: 'See the checks' };
    if (failed.length > 0) {
        const says = `${listed(failed.map(({ name }) => `“${name}”`))} failed.`;
        return add('checks', 'verified', { ...tollgate, to: named('person'), says, bad: true, link });
    }
    const passed = checks.length === 1 ? `“${checks[0].name}” passed.` : `All ${checks.length} checks passed.`;
    add('checks', 'verified', { ...tollgate, to: named(next.key), says: `It keeps your rules. ${passed}`, link });
}

const weights: Severity[] = ['critical', 'high', 'medium', 'low'];

/** What somebody who read the change says of it. */
function readerSays(reader: Member, told: Told, cast: Cast, to: string): Said | null {
    const { run, security, proof } = told;
    const { role, state, why, name, key } = reader;
    const from = cast.readers.length > 1 ? name : 'Checker';
    const said = { by: 'checker' as const, from, to, own: false };
    if (state === 'nothing') return { ...said, says: `No answer. ${why ?? ''}`.trim(), bad: true };
    if (state !== 'done') return null;
    switch (role) {
        case 'reviewer': {
            const answer = run.review?.risk?.reviews?.find((one) => `reader:${one.reviewer}` === key);
            const link = { href: '#risk', says: 'See what was found' };
            if (!answer || answer.findings.length === 0) {
                if (reader.found) return { ...said, says: `${count(reader.found, 'finding')}.`, bad: true, link };
                return { ...said, says: 'Found nothing wrong.' };
            }
            return { ...said, ...worst(answer.findings), own: true, bad: true, link };
        }
        case 'security': {
            const link = { href: '#security', says: 'See every point' };
            const points = (security?.topics ?? []).flatMap((topic) => topic.points);
            const open = points.some((point) => point.state === 'open');
            const summary = security?.check?.summary;
            return { ...said, says: summary || `${standing(points)}.`, own: !!summary, bad: open, link };
        }
        case 'guide':
            return { ...said, says: 'Wrote a guide to the change.', link: { href: '#changes', says: 'Read it' } };
        case 'proof': {
            if (!proof?.stands) return null;
            const { title, text, tone } = verdict(proof.stands);
            return {
                ...said,
                says: `${title}. ${text}`,
                bad: tone === 'bad',
                link: { href: '#proof', says: 'See it' },
            };
        }
        default:
            return null;
    }
}

/** The heaviest finding in its own words, and how many more there are. */
function worst(findings: Finding[]): { says: string } {
    const [first] = [...findings].sort((a, b) => weights.indexOf(a.severity) - weights.indexOf(b.severity));
    const where = first.path ? ` (${first.path}${first.line ? `:${first.line}` : ''})` : '';
    const rest = findings.length - 1;
    return {
        says: `${first.message}${where}${rest > 0 ? `\n\nAnd ${count(rest, 'more finding', 'more findings')}.` : ''}`,
    };
}

/** What came of the change once somebody read it. */
function decided(told: Told, named: Named, add: Add) {
    const { run, events, approvers, declinedFor, next, project, steps } = told;
    const person = { by: 'person' as const, from: decides(told) };
    if (run.status === 'sent_back') {
        const sent = events.filter(({ kind }) => kind === 'sent_back').pop();
        const wrote = sent ? (JSON.parse(sent.payload) as { notes?: unknown }).notes : null;
        const words = typeof wrote === 'string' ? wrote : null;
        const link = next ? { href: `/runs/${next.id}`, says: `See attempt ${next.number}` } : undefined;
        add('back', 'gate', { ...person, to: named('coder'), says: words ?? 'Sent it back.', own: !!words, link });
    }
    if (run.status === 'declined') {
        add('no', 'gate', {
            ...person,
            to: named('coder'),
            says: declinedFor || 'Said no.',
            own: !!declinedFor,
            bad: true,
        });
    }
    if (approvers.length > 0) {
        const from = listed(approvers);
        const says = 'Said yes to this exact change.';
        add('yes', 'gate', {
            ...person,
            from: from[0].toUpperCase() + from.slice(1),
            to: 'Tollgate',
            says,
            own: false,
        });
    }
    if (steps.some(({ key, state }) => key === 'delivered' && state === 'done')) {
        const to = hostNames[project.code_host];
        const says = 'Sent exactly the change that got the yes.';
        add('out', 'delivered', { by: 'tollgate', from: 'Tollgate', to, says, own: false });
    }
}

const count = (value: number, one: string, more = `${one}s`) => `${value} ${value === 1 ? one : more}`;
const listed = (all: string[]) =>
    all.length < 2 ? (all[0] ?? '') : `${all.slice(0, -1).join(', ')} and ${all[all.length - 1]}`;
