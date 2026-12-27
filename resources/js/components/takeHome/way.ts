import type { StepState } from '../../types';

export type HomeKey = 'folder' | 'committed' | 'pushed' | 'merged';
export type Host = 'github' | 'gitlab' | 'azure_devops' | 'bitbucket';

/** How far an approved change is in the folder it was made for, and what its owner does next. */
export interface Home {
    /** Empty when Tollgate can't read the folder. */
    steps: { key: HomeKey; state: StepState }[];
    /** The branch the change is on, or the one it is to go on. */
    branch: string;
    /** The branch it is to end up on. */
    target: string | null;
    remote: string | null;
    host: Host | null;
    /** The files that aren't as they were approved. */
    unlike: string[];
    /** Whether it is in the folder's files and not, or not all of it, staged for a commit. */
    unstaged: boolean;
    /** Null for anyone but whoever asked for the run, and once nothing is left. */
    next: {
        command: string | null;
        open: { host: Host; url: string } | null;
        fetch: string | null;
        merge: string | null;
    } | null;
    /** One command that asks before each step that is left. Null when `next` is. */
    whole: string | null;
    /** Takes the folder from the run's branch back to `target`, once the change is there. */
    back: string | null;
    unread: string | null;
}

/** The step to do now, or none when all are done. */
export const current = (home: Home) => home.steps.find((step) => step.state === 'current')?.key ?? null;

export const isHome = (home: Home) => home.steps.length > 0 && home.steps.every((step) => step.state === 'done');

/** Whether the change is in the folder at all. */
export const isTaken = (home: Home) => home.steps[0]?.state === 'done';

/** A place on the way: where it is, and how much of the way is behind whoever stands there. */
export interface Stop {
    x: number;
    y: number;
    at: number;
}

export interface Way {
    /** The way of the change, from the main road and back to it. */
    path: string;
    stops: Stop[];
}

export const HEIGHT = 156;
const SIDE = 74;
const MAIN = 124;

/** How the road is drawn `width` pixels wide: the change turns off, and joins the main road where it is merged. */
export function wayOf(keys: HomeKey[], width: number): Way {
    // Under the picture the steps stand side by side, each below its stop. A narrow page lists
    // them, so there the first stop leaves room to turn off.
    const lead = width < 520 ? 40 : 0;
    const gap = (width - lead) / keys.length;
    const joins = keys.indexOf('merged');
    const spots = keys.map((_, index) => ({
        x: lead + gap * (index + 0.5),
        y: joins >= 0 && index >= joins ? MAIN : SIDE,
    }));
    const road = new Road(0, MAIN);
    const lengths = spots.map(({ x, y }, index) => {
        if (index === 0 && x > 120) road.to(x - 110, MAIN);
        road.to(x, y);
        return road.length;
    });
    road.to(joins >= 0 ? width : Math.min(width, spots[spots.length - 1].x + 40), joins >= 0 ? MAIN : SIDE);
    return { path: road.path, stops: spots.map((spot, index) => ({ ...spot, at: lengths[index] / road.length })) };
}

/** A line that bends from one height to another, and how long it is so far. */
class Road {
    path: string;
    length = 0;

    constructor(
        private x: number,
        private y: number,
    ) {
        this.path = `M${x} ${y}`;
    }

    to(x: number, y: number) {
        const middle = (this.x + x) / 2;
        this.path += y === this.y ? `L${x} ${y}` : `C${middle} ${this.y} ${middle} ${y} ${x} ${y}`;
        this.length += y === this.y ? Math.abs(x - this.x) : bend([this.x, this.y], [x, y]);
        this.x = x;
        this.y = y;
    }
}

/** The length of the curve between two points, whose handles are level halfway. */
function bend([x0, y0]: [number, number], [x1, y1]: [number, number]): number {
    const middle = (x0 + x1) / 2;
    const at = (t: number) => {
        const [a, b, c, d] = [(1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t ** 2, t ** 3];
        return [a * x0 + (b + c) * middle + d * x1, (a + b) * y0 + (c + d) * y1];
    };
    let length = 0;
    let from = at(0);
    for (let step = 1; step <= 60; step++) {
        const to = at(step / 60);
        length += Math.hypot(to[0] - from[0], to[1] - from[1]);
        from = to;
    }
    return length;
}

export const hostNames: Record<Host, string> = {
    github: 'GitHub',
    gitlab: 'GitLab',
    azure_devops: 'Azure DevOps',
    bitbucket: 'Bitbucket',
};

/** What a code host calls a request to merge. */
export const requestOn = (host: Host | null) => (host === 'gitlab' ? 'merge request' : 'pull request');

/** What is pressed in a code host's form to create the request. */
const createsOn: Record<Host, string> = {
    github: 'Create pull request',
    gitlab: 'Create merge request',
    azure_devops: 'Create',
    bitbucket: 'Create pull request',
};

/** The button to the code host. It opens a form and creates nothing, so it doesn't say that it does. */
export const toForm = (host: Host) => `Open the form on ${hostNames[host]}`;

export const aboutForm = (host: Host) =>
    `What opens is only a form. There is no ${requestOn(host)} until you press “${createsOn[host]}” there.`;

/** Where a push goes, in words: the code host if it is known, or the remote's own name. */
export const pushesTo = (home: Home) => (home.host ? hostNames[home.host] : (home.remote ?? 'the remote'));

/** The name of a step, and what is under it. */
export function labelOf(home: Home, key: HomeKey): [string, string] {
    switch (key) {
        case 'folder':
            return ['In the folder', home.branch];
        case 'committed':
            return ['Committed', isDone(home, key) ? 'In the project’s history' : ''];
        case 'pushed':
            return ['Pushed', `To ${pushesTo(home)}`];
        case 'merged':
            return ['Merged', `Into ${home.target}`];
    }
}

const isDone = (home: Home, key: HomeKey) => home.steps.find((step) => step.key === key)?.state === 'done';

/** What the card says of the whole way, to its owner if it is `mine` and else to a colleague. */
export function headline(home: Home, mine: boolean): string {
    const { target } = home;
    switch (current(home)) {
        case null:
            return target ? `Done. The change is in ${target}` : 'Done. The change is committed';
        case 'folder':
            return mine ? 'Approved. Take the change into your folder' : 'Approved. Next it goes into the folder';
        case 'committed':
            return mine ? 'It’s in your folder. Commit it' : 'It’s in the folder. Next it is committed';
        case 'pushed': {
            const now = isDone(home, 'merged') ? `It’s in ${target}.` : 'It’s committed.';
            return `${now} ${mine ? 'Push it' : 'Next it is pushed'}`;
        }
        case 'merged':
            return mine ? `Almost done. Merge it into ${target}` : `Almost done. Next it is merged into ${target}`;
    }
}

/** What a step does, for whoever does it or wants to know. */
export function explain(home: Home, key: HomeKey): string {
    const { branch, target } = home;
    switch (key) {
        case 'folder':
            return `Puts exactly what was approved on a branch of its own, ${branch}, and stages it. Your other branches stay as they are. If the same files have changes nobody committed, Git stops and leaves those as they are. Commit them first, or put them away with git stash.`;
        case 'committed':
            if (home.unstaged && !isDone(home, key)) {
                return 'It’s in the folder’s files, but Git doesn’t have all of it staged yet. This stages it as it was approved and makes it part of the project’s history. Later edits to those files stay in the folder.';
            }
            return 'Makes it part of the project’s history, with a line that says what it does. Until then it is only staged.';
        case 'pushed':
            return isDone(home, 'merged')
                ? `Sends ${target} to ${pushesTo(home)}. So far the change is only on this computer.`
                : `Sends the branch to ${pushesTo(home)}, where a team can see it. Nothing is merged yet.`;
        case 'merged':
            return home.remote
                ? `Takes the branch into ${target}, once whoever looks after the project agrees.`
                : `Takes the branch into ${target}. After that nothing is left.`;
    }
}

/** What the one command does from here on. */
export function aboutWhole(home: Home): string {
    if (current(home) === 'merged' && home.remote) {
        return `It asks ${pushesTo(home)} whether the change is merged, and once it is, offers to take your folder back to ${home.target}. Before the merge it changes nothing.`;
    }
    return 'It goes all the way with you: it shows each Git command and asks before it runs it. Leave whenever you like, and the same command goes on from there.';
}

/** The first of the files that aren't as approved, and how many more there are. */
export function named(files: string[], most = 4): string {
    const more = files.length - most;
    return more > 0 ? `${files.slice(0, most).join(', ')} and ${more} more` : files.join(', ');
}
