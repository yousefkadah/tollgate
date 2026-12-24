/**
 * QR codes (ISO/IEC 18004) for text an authenticator app reads: bytes, at error correction
 * level M, up to version 20. It is made here, so a key never goes to a service that draws one.
 */

/** Check bytes in each block, and how many blocks there are, by version. */
const CHECKS = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26];
const BLOCKS = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16];

/** How many modules hold data and check bits, once every fixed pattern is drawn. */
function room(version: number): number {
    let modules = (16 * version + 128) * version + 64;
    if (version >= 2) {
        const marks = Math.floor(version / 7) + 2;
        modules -= (25 * marks - 10) * marks - 55;
    }
    return version >= 7 ? modules - 36 : modules;
}

const bytesIn = (version: number) => Math.floor(room(version) / 8);
const dataIn = (version: number) => bytesIn(version) - CHECKS[version - 1] * BLOCKS[version - 1];

/** Multiplies in the field of 256 elements that the check bytes are counted in. */
function times(a: number, b: number): number {
    let product = 0;
    for (let bit = 7; bit >= 0; bit--) {
        product = (product << 1) ^ ((product >>> 7) * 0x11d);
        product ^= ((b >>> bit) & 1) * a;
    }
    return product;
}

/** The polynomial whose remainder is `count` check bytes, without its leading 1. */
function divisor(count: number): number[] {
    const found = Array<number>(count).fill(0);
    found[count - 1] = 1;
    let root = 1;
    for (let step = 0; step < count; step++) {
        for (let at = 0; at < count; at++) {
            found[at] = times(found[at], root) ^ (found[at + 1] ?? 0);
        }
        root = times(root, 2);
    }
    return found;
}

function checksOf(data: number[], by: number[]): number[] {
    const left = Array<number>(by.length).fill(0);
    for (const byte of data) {
        const factor = byte ^ left.shift()!;
        left.push(0);
        by.forEach((one, at) => (left[at] ^= times(one, factor)));
    }
    return left;
}

/** The text as the code's bytes, with what says how long it is and filled up to the end. */
function dataOf(text: Uint8Array, version: number): number[] {
    const bits: number[] = [];
    const add = (value: number, length: number) => {
        for (let bit = length - 1; bit >= 0; bit--) bits.push((value >>> bit) & 1);
    };
    add(0b0100, 4);
    add(text.length, version < 10 ? 8 : 16);
    text.forEach((byte) => add(byte, 8));
    const all = dataIn(version) * 8;
    add(0, Math.min(4, all - bits.length));
    add(0, (8 - (bits.length % 8)) % 8);
    for (let fill = 0xec; bits.length < all; fill ^= 0xec ^ 0x11) add(fill, 8);
    return Array.from({ length: all / 8 }, (_, at) => parseInt(bits.slice(at * 8, at * 8 + 8).join(''), 2));
}

/** Splits the data in blocks, adds each one's check bytes and takes one byte of each in turn. */
function woven(data: number[], version: number): number[] {
    const blocks = BLOCKS[version - 1];
    const checks = CHECKS[version - 1];
    const all = bytesIn(version);
    const short = blocks - (all % blocks);
    const length = Math.floor(all / blocks) - checks;
    const by = divisor(checks);
    let from = 0;
    const split = Array.from({ length: blocks }, (_, block) => {
        const own = data.slice(from, (from += length + (block < short ? 0 : 1)));
        return { own, checks: checksOf(own, by) };
    });
    const out: number[] = [];
    for (let at = 0; at <= length; at++) split.forEach(({ own }) => at < own.length && out.push(own[at]));
    for (let at = 0; at < checks; at++) split.forEach((block) => out.push(block.checks[at]));
    return out;
}

/** Where the small squares sit, along each side. */
function marksOf(version: number): number[] {
    if (version === 1) return [];
    const count = Math.floor(version / 7) + 2;
    const step = Math.ceil((version * 4 + 4) / (count * 2 - 2)) * 2;
    const last = version * 4 + 10;
    return [6, ...Array.from({ length: count - 1 }, (_, at) => last - (count - 2 - at) * step)];
}

const masks: ((x: number, y: number) => boolean)[] = [
    (x, y) => (x + y) % 2 === 0,
    (_, y) => y % 2 === 0,
    (x) => x % 3 === 0,
    (x, y) => (x + y) % 3 === 0,
    (x, y) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0,
    (x, y) => ((x * y) % 2) + ((x * y) % 3) === 0,
    (x, y) => (((x * y) % 2) + ((x * y) % 3)) % 2 === 0,
    (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
];

/** `value` followed by the remainder that lets a reader notice a wrong bit in it. */
function guarded(value: number, bits: number, by: number): number {
    let left = value;
    for (let step = 0; step < bits; step++) left = (left << 1) ^ ((left >>> (bits - 1)) * by);
    return (value << bits) | left;
}

/** How hard a code is to read, by the standard's four rules. Lower is better. */
function trouble(code: boolean[][]): number {
    const lines = [...code, ...code.map((_, x) => code.map((row) => row[x]))].map((line) =>
        line.map((dark) => (dark ? '1' : '0')).join(''),
    );
    let points = 0;
    for (const line of lines) {
        for (const run of line.match(/0{5,}|1{5,}/g) ?? []) points += run.length - 2;
        points += 40 * (line.match(/(?=00001011101|10111010000)/g) ?? []).length;
    }
    let dark = 0;
    code.forEach((row, y) =>
        row.forEach((one, x) => {
            if (one) dark++;
            const next = code[y + 1];
            if (next && x + 1 < row.length && one === row[x + 1] && one === next[x] && one === next[x + 1]) points += 3;
        }),
    );
    return points + 10 * Math.floor(Math.abs((dark / code.length ** 2) * 100 - 50) / 5);
}

/** The QR code that says `text`, row by row, dark where true. */
export function qr(text: string): boolean[][] {
    const bytes = new TextEncoder().encode(text);
    let version = 1;
    while (version <= CHECKS.length && 4 + (version < 10 ? 8 : 16) + bytes.length * 8 > dataIn(version) * 8) version++;
    if (version > CHECKS.length) throw new Error('This is too long for a QR code.');

    const size = version * 4 + 17;
    const code = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
    const fixed = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
    const set = (x: number, y: number, dark: boolean) => {
        if (x < 0 || y < 0 || x >= size || y >= size) return;
        code[y][x] = dark;
        fixed[y][x] = true;
    };

    for (let at = 0; at < size; at++) {
        set(6, at, at % 2 === 0);
        set(at, 6, at % 2 === 0);
    }
    for (const [x, y] of [
        [3, 3],
        [size - 4, 3],
        [3, size - 4],
    ]) {
        for (let dy = -4; dy <= 4; dy++) {
            for (let dx = -4; dx <= 4; dx++) {
                const away = Math.max(Math.abs(dx), Math.abs(dy));
                set(x + dx, y + dy, away !== 2 && away !== 4);
            }
        }
    }
    const marks = marksOf(version);
    marks.forEach((x, across) =>
        marks.forEach((y, down) => {
            const last = marks.length - 1;
            // The three corners have their large square.
            if ((across === 0 && (down === 0 || down === last)) || (across === last && down === 0)) return;
            for (let dy = -2; dy <= 2; dy++) {
                for (let dx = -2; dx <= 2; dx++) set(x + dx, y + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
            }
        }),
    );
    if (version >= 7) {
        const bits = guarded(version, 12, 0x1f25);
        for (let bit = 0; bit < 18; bit++) {
            const dark = ((bits >>> bit) & 1) === 1;
            const across = size - 11 + (bit % 3);
            set(across, Math.floor(bit / 3), dark);
            set(Math.floor(bit / 3), across, dark);
        }
    }
    const format = (mask: number) => {
        // Level M is 00, in front of the mask's number.
        const bits = guarded(mask, 10, 0x537) ^ 0x5412;
        const dark = (bit: number) => ((bits >>> bit) & 1) === 1;
        for (let bit = 0; bit < 6; bit++) set(8, bit, dark(bit));
        set(8, 7, dark(6));
        set(8, 8, dark(7));
        set(7, 8, dark(8));
        for (let bit = 9; bit < 15; bit++) set(14 - bit, 8, dark(bit));
        for (let bit = 0; bit < 8; bit++) set(size - 1 - bit, 8, dark(bit));
        for (let bit = 8; bit < 15; bit++) set(8, size - 15 + bit, dark(bit));
        set(8, size - 8, true);
    };
    format(0);

    // Two columns at a time from the right, up and down in turn, past the fixed patterns.
    const stream = woven(dataOf(bytes, version), version);
    let bit = 0;
    for (let right = size - 1; right >= 1; right -= 2) {
        if (right === 6) right = 5;
        const up = ((right + 1) & 2) === 0;
        for (let step = 0; step < size; step++) {
            const y = up ? size - 1 - step : step;
            for (const x of [right, right - 1]) {
                if (fixed[y][x] || bit >= stream.length * 8) continue;
                code[y][x] = ((stream[bit >>> 3] >>> (7 - (bit & 7))) & 1) === 1;
                bit++;
            }
        }
    }

    const masked = (mask: number) =>
        code.forEach((row, y) => row.forEach((dark, x) => !fixed[y][x] && (row[x] = dark !== masks[mask](x, y))));
    let best = 0;
    let least = Infinity;
    for (let mask = 0; mask < masks.length; mask++) {
        masked(mask);
        format(mask);
        const points = trouble(code);
        if (points < least) [best, least] = [mask, points];
        masked(mask);
    }
    masked(best);
    format(best);
    return code;
}

/** The dark modules as one SVG path, one unit each. */
export const qrPath = (code: boolean[][]) =>
    code.flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x} ${y}h1v1h-1z`] : []))).join('');
