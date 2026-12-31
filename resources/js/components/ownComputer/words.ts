import type { IconName } from '../icons';

/** One thing Claude Code did: a file it read or changed, or what it looked for. */
export interface Step {
    does: 'reads' | 'searches' | 'changes' | 'writes';
    what: string;
}

/** A Claude Code at work with nobody beside it. */
export interface Working {
    /** Its run, or the part of one. */
    run: number;
    /** The title of that part, in a team. */
    title: string | null;
    /** Whether it only reads, to plan who does what. */
    plans: boolean;
    since: string;
    /** The last things it did, the newest last. */
    steps: Step[];
    /** How many files it has read. */
    read: number;
    changed: string[];
    /** What it said last. */
    says: string | null;
}

/** Why it ended before its work was done. */
export type Why =
    | 'asked'
    | 'share'
    | 'nothing_left'
    | 'signed_out'
    | 'too_long'
    | 'refused'
    | 'nothing'
    | 'failed'
    | 'gone';

export interface Stopped {
    why: Why;
    /** The part of a team it is about. */
    title: string | null;
    /** More about it, such as the files the rules refuse. */
    detail: string | null;
    /** What Claude Code said last. */
    said: string | null;
    /** The files it had changed by then, all of them since the last start from the source. */
    changed: string[];
    at: string;
}

/** The Claude Code of whoever started the run, as Tollgate can start it for them. */
export interface Claude {
    may_start: boolean;
    /** Why Tollgate can't start it, if it can't. */
    why_not: string | null;
    /** Whether its person would rather open it in a terminal and work with it. */
    in_terminal: boolean;
    at_work: {
        by: 'page' | 'terminal';
        since: string | null;
        /** Whether it was asked to stop, and hasn't yet. */
        stopping: boolean;
        agents: Working[];
    } | null;
    stopped: Stopped | null;
    /** What its person added to the task so far, the latest last. It is told all of that. */
    notes: string[];
    /** The project's own instructions that it gets, and those too long for that. Null once it is at work. */
    instructions: { files: string[]; too_long: string[] } | null;
}

/** What it gets of the project's own instructions, for whoever is about to start it. Null if there are none. */
export function instructed({ instructions }: Claude, several: boolean): string | null {
    const { files, too_long } = instructions ?? { files: [], too_long: [] };
    const told = `${several ? 'Each of them gets' : 'It gets'} your project’s own instructions: ${listed(files)}.`;
    if (too_long.length === 0) return files.length === 0 ? null : told;
    const one = too_long.length === 1;
    const long = `${listed(too_long)} ${one ? 'is' : 'are'} too long to give, so ${several ? 'they look' : 'it looks'} up there what the task needs.`;
    return files.length === 0 ? long : `${told} ${long}`;
}

/** The first few of `names`, as a sentence says them. */
function listed(names: string[]): string {
    const shown = names.length > 3 ? [...names.slice(0, 2), `${names.length - 2} more`] : names;
    return shown.length > 1 ? `${shown.slice(0, -1).join(', ')} and ${shown.at(-1)}` : shown.join('');
}

/** How a run stands with whoever runs its agent on their own computer. */
export interface OwnComputer {
    /** What the requester types in a terminal; null for anyone else. */
    command: string | null;
    opened_at: string | null;
    waits_until: string;
    /** Whether nobody's Claude Code is at work on it. */
    left_alone: boolean;
    /** Null for anyone but the requester. */
    claude: Claude | null;
}

/** Whether its person starts it here, and not in a terminal: because they can't, or would rather not. */
export const startsHere = (claude: Claude | null | undefined) => claude?.may_start === true && !claude.in_terminal;

/** What its person has to know first: who has it, or what they can do. */
export type State = 'new' | 'working' | 'terminal' | 'stopped' | 'left';

export function stateOf({ claude, opened_at }: OwnComputer): State {
    if (claude?.at_work) return claude.at_work.by === 'page' ? 'working' : 'terminal';
    if (claude?.stopped) return 'stopped';
    return opened_at === null ? 'new' : 'left';
}

/** Who has it, or what its person can do now: in a run of a `team`, or one that only `reports`. */
export function heading(
    standing: OwnComputer,
    requester: string,
    { team = false, reports = false }: { team?: boolean; reports?: boolean } = {},
): { title: string; text: string } {
    const { command, claude } = standing;
    if (command === null) {
        return standing.left_alone
            ? {
                  title: `Waiting for ${requester}`,
                  text: 'Their own Claude Code does the work on their computer, once they start it.',
              }
            : {
                  title: `At work on ${requester}’s computer`,
                  text: `Their own Claude Code has it. The ${reports ? 'report' : 'change'} comes here once it is done.`,
              };
    }
    const here = startsHere(claude);
    switch (stateOf(standing)) {
        case 'working':
            return claude?.at_work?.stopping
                ? { title: 'Claude Code is stopping', text: soFarIt(reports) }
                : {
                      title: atWork(claude?.at_work?.agents ?? [], reports),
                      text: reports
                          ? 'Its report comes here once it is done. You can close this page meanwhile.'
                          : 'You can close this page. It goes on without it.',
                  };
        case 'terminal':
            return reports
                ? {
                      title: 'Claude Code reads your code, started in your terminal',
                      text: 'It needs nothing from you. Its report comes here once it is done.',
                  }
                : {
                      title: 'Claude Code is open in your terminal',
                      text: 'Leave it with /exit once it is done, and hand the change over there.',
                  };
        case 'stopped':
            return whyItStopped(claude!.stopped!, reports);
        case 'left':
            return closed(here, reports);
        case 'new':
            return {
                title: here
                    ? `Your turn: start ${team ? 'your team' : 'Claude Code'}`
                    : `Your turn: ${team ? 'run your team' : 'open Claude Code'}`,
                text: 'It works on this computer, signed in as you, on your own Claude plan.',
            };
    }
}

/** What there is of its work so far. One that only `reports` leaves nothing behind before it is done. */
const soFarIt = (reports: boolean) => (reports ? 'There is no report yet.' : 'What it did so far is kept.');

/** It was open, and nobody has it now. `here` says whether it goes on from this page. */
export const closed = (here: boolean, reports = false) => ({
    title: 'Claude Code isn’t open any more',
    text: reports
        ? `There is no report yet. ${here ? 'Start it again here, or in a terminal.' : 'The same command starts it again.'}`
        : here
          ? 'What it did is kept. Go on here, or in a terminal.'
          : 'What it did is kept. The same command goes on where it was.',
});

/** What they all do, as a title. */
export function atWork(agents: Working[], reports = false): string {
    if (agents.length === 0) return 'Claude Code is starting';
    if (reports) return 'Claude Code reads your code';
    if (agents.some((agent) => agent.plans)) return 'Claude Code plans who does what';
    if (agents.length > 1) return `${agents.length} agents are at work`;
    const [only] = agents;
    return only.title ? `One agent is at work on “${only.title}”` : 'Claude Code is at work';
}

const verbs: Record<Step['does'], { icon: IconName; now: string; before: string }> = {
    reads: { icon: 'lessons', now: 'Reads', before: 'Read' },
    searches: { icon: 'analyze', now: 'Looks for', before: 'Looked for' },
    changes: { icon: 'edit', now: 'Changes', before: 'Changed' },
    writes: { icon: 'plus', now: 'Writes', before: 'Wrote' },
};

/** What a search looks for. `null` for a pattern that every file matches, which tells nobody anything. */
export const lookedFor = (pattern: string) => (/^[\s.*/^$+?]*$/.test(pattern) ? null : pattern.replace(/^\*\*\//, ''));

/** One step in words. The latest one goes on. */
export function told({ does, what }: Step, latest: boolean): string {
    if (does === 'searches' && lookedFor(what) === null) {
        return latest ? 'Looks through the project' : 'Looked through the project';
    }
    return latest ? verbs[does].now : verbs[does].before;
}
export const iconOf = ({ does }: Step) => verbs[does].icon;

/** A path as its folder and its name. The end of a long folder tells more than its start. */
export function placeOf(path: string, most = 26): { folder: string; name: string } {
    const folders = path.split('/');
    const name = folders.pop() ?? path;
    if (folders.length === 0) return { folder: '', name };
    let folder = `${folders.pop()}/`;
    while (folders.length > 0 && folder.length + folders[folders.length - 1].length < most) {
        folder = `${folders.pop()}/${folder}`;
    }
    return { folder: folders.length > 0 ? `…/${folder}` : folder, name };
}

/** What it does this moment, for the little room there is on the road. */
export function doesNow({ steps, plans }: Working): string {
    const step = steps[steps.length - 1];
    if (!step) return plans ? 'Planning' : 'Starting';
    if (step.does === 'searches') return 'Looks through the code';
    return `${told(step, true)} ${placeOf(step.what).name}`;
}

const files = (count: number) => `${count} ${count === 1 ? 'file' : 'files'}`;

/** How much it read and changed so far, once there is something. */
export function soFar({ read, changed }: Working): string | null {
    if (read === 0) return changed.length === 0 ? null : `Changed ${files(changed.length)}`;
    return `Read ${files(read)}${changed.length > 0 ? `, changed ${changed.length}` : ''}`;
}

/** How many files are in its folder as it changed them. */
export const kept = (count: number) => `${files(count)} changed so far`;

/** Why it stopped and what to do about it. */
export function whyItStopped({ why, title, detail, said }: Stopped, reports = false): { title: string; text: string } {
    const it = title ? `“${title}”` : 'Claude Code';
    const kept = reports ? 'There is no report yet.' : 'What it did is kept.';
    switch (why) {
        case 'asked':
            return { title: 'You stopped Claude Code', text: soFarIt(reports) };
        case 'share':
            return { title: 'Claude Code stopped at your share of the plan', text: detail ?? kept };
        case 'nothing_left':
            return {
                title: 'Your Claude plan has nothing left for now',
                text: `${kept} ${reports ? 'Start it again' : 'Go on'} once the plan resets.`,
            };
        case 'signed_out':
            return {
                title: 'Claude Code isn’t signed in on this computer',
                text: 'Open a terminal once, type claude, and then /login. After that, go on here.',
            };
        case 'too_long':
            return {
                title: `${it} took longer than an agent may`,
                text: `${kept} It may need a smaller task, or a hint.`,
            };
        case 'refused':
            if (reports) {
                return {
                    title: 'Files changed in a run that only reads',
                    text: 'So its report doesn’t count. Start it again, and the files are put back first.',
                };
            }
            return {
                title: `Your rules refuse what ${it} changed`,
                text: 'Go on, and it is told why. Files your rules keep from it are put back first.',
            };
        case 'nothing':
            if (reports) {
                return {
                    title: 'Claude Code ended without a report',
                    text: 'Tell it more about what you want to know, and start it again.',
                };
            }
            return {
                title: said
                    ? 'Claude Code has a question, or found nothing to change'
                    : 'Claude Code ended without a change',
                text: said
                    ? 'Read what it says. Answer it here, and go on.'
                    : 'Tell it more about the task, and go on.',
            };
        case 'failed':
            return {
                title: `${it} stopped with an error`,
                text: detail ?? `${kept} ${reports ? 'Starting it again' : 'Going on'} often helps.`,
            };
        case 'gone':
            return {
                title: 'Claude Code ended without a word',
                text: `This computer was switched off, or something ended it. ${kept}`,
            };
    }
}

/** What asks its person to add something to the task. */
export const asksFor = (stopped: Stopped | null) => (stopped?.why === 'nothing' ? 'Your answer' : 'Anything to add?');
