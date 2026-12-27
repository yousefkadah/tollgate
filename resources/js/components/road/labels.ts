/*
 * Where the names over a road hang, so that none covers another. The names stay in the page, so a
 * screen reader finds them and a person can press them.
 */

/** A name over the road, and where in the picture what it names is. */
export interface Label {
    x: number;
    y: number;
    /** Half its width and all of its height, with the room to the next one. */
    half: number;
    high: number;
    /** Whether it is there however far it has to move. */
    first: boolean;
    /**
     * Over what it names, or under it. Names on a `stair` are for things that stand close beside
     * each other: they go up in steps from both sides towards the middle, each with a line down.
     */
    hangs: 'over' | 'under' | 'stair';
}

/** Where a name ended up: its middle, its lower edge, and how far it is from what it names. */
export interface Hung {
    x: number;
    y: number;
    stem: number;
}

/** A part of the picture where no name can be, from its middle and its lower edge. */
export type Taken = Pick<Label, 'x' | 'y' | 'half' | 'high'>;

/** How far the end of a name on a stair is past what it names, where there is room for that. */
const PAST = 11;
/** How far the lowest of such names hang from the highest of what they name. */
export const GAP = 5;
/** How often a name moves on to where there may be room for it. */
const TRIES = 6;
/** How far a name can go up over the edge of what it hangs under. */
const OVER = 12;

/** Hangs `labels` in a picture of a size, the most important ones first. `null` for one there is no room for. */
export function hung(
    labels: Label[],
    { width, height }: { width: number; height: number },
    busy: Taken[] = [],
): (Hung | null)[] {
    const taken = [...busy];
    const places: (Hung | null)[] = labels.map(() => null);
    const inside = ({ half }: Label, x: number) => Math.max(half + 2, Math.min(width - half - 2, x));
    const hits = (x: number, y: number, { half, high }: Label) =>
        taken.find((one) => Math.abs(one.x - x) < one.half + half && overlaps(one, y, high));
    const put = (index: number, x: number, y: number, stem: number) => {
        taken.push({ x, y, half: labels[index].half, high: labels[index].high });
        places[index] = { x, y, stem };
    };

    const seen = labels
        .map((label, index) => ({ label, index }))
        .filter(({ label: { x, y, high } }) => x >= 0 && x <= width && y >= 0 && y <= height + high);

    const steps = seen.filter(({ label }) => label.hangs === 'stair').sort((a, b) => a.label.x - b.label.x);
    const ground = Math.min(...steps.map(({ label }) => label.y)) - GAP;
    const gaps = steps.slice(1).map(({ label }, index) => label.x - steps[index].label.x);
    const past = Math.max(3, Math.min(PAST, ...gaps.map((gap) => gap / 2)));
    const before: { from: number; to: number; line: number; step: number }[] = [];
    // The outermost ones first, so no line has to pass a name.
    const half = Math.ceil(steps.length / 2);
    const left = steps.slice(0, half).map((one) => ({ ...one, way: -1 }));
    const right = steps.slice(half).map((one) => ({ ...one, way: 1 }));
    for (const { label, index, way } of [...left, ...right.reverse()]) {
        const x = inside(label, label.x + way * (label.half - past));
        const [from, to] = [x - label.half, x + label.half];
        const crossed = (step: number) =>
            before.some((one) =>
                one.step === step
                    ? from < one.to && to > one.from
                    : one.step > step && one.line > from && one.line < to,
            );
        let step = 0;
        while (crossed(step)) step++;
        before.push({ from, to, line: label.x, step });
        const y = ground - step * label.high;
        if (y >= label.high && !hits(x, y, label)) put(index, x, y, label.y - y);
    }

    const others = seen.filter(({ label }) => label.hangs !== 'stair');
    others.sort((a, b) => Number(b.label.first) - Number(a.label.first));
    for (const { label, index } of others) {
        const under = label.hangs === 'under';
        const start = under ? Math.min(height - 2, label.y + label.high) : Math.max(label.high, label.y);
        /** Beside a name that is in the way, as long as this one is still under what it names. */
        const beside = (y: number, hit: Taken) =>
            [
                [inside(label, label.x), hit.y - hit.high],
                [hit.x - hit.half - label.half, y],
                [hit.x + hit.half + label.half, y],
            ].find(
                ([x, up]) =>
                    start - up <= OVER &&
                    Math.abs(x - label.x) <= label.half - PAST &&
                    inside(label, x) === x &&
                    !hits(x, up, label),
            );
        let [x, y] = [inside(label, label.x), start];
        for (let tries = 0; tries < TRIES; tries++) {
            const hit = hits(x, y, label);
            if (!hit) break;
            const free = under && beside(y, hit);
            if (free) {
                [x, y] = free;
                break;
            }
            y = under ? hit.y + label.high : hit.y - hit.high;
        }
        const moved = Math.abs(y - start);
        // Far from its truck a name says nothing. The truck itself can still be pressed.
        if (!label.first && moved > 2.2 * label.high) continue;
        if (y < label.high - 2 || (under && y > height)) continue;
        put(index, x, y, moved > OVER ? moved : 0);
    }
    return places;
}

const overlaps = (one: Taken, y: number, high: number) => (one.y > y ? one.y - y < one.high : y - one.y < high);
