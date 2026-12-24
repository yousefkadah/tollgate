import { describe, expect, it } from 'vite-plus/test';

import { qr, qrPath } from './qr';

/** The letter A, read back from this very picture by a phone's own reader. */
const letter = [
    '#######.#..#..#######',
    '#.....#.#####.#.....#',
    '#.###.#...#.#.#.###.#',
    '#.###.#.##.##.#.###.#',
    '#.###.#..###..#.###.#',
    '#.....#..#.##.#.....#',
    '#######.#.#.#.#######',
    '........##.##........',
    '#.##.###..###.#..#.##',
    '.#.##..#.#.####..#...',
    '##..###.##.#.....##.#',
    '#.##.#.....#..#####..',
    '#..####..#..#..#..#..',
    '........#.##..#..#..#',
    '#######.#..##..#.#...',
    '#.....#.##.....##.##.',
    '#.###.#..##.#####...#',
    '#.###.#.####..######.',
    '#.###.#.#.#.#.##.....',
    '#.....#...#..#.#..#.#',
    '#######.#....#..#....',
];

const drawn = (code: boolean[][]) => code.map((row) => row.map((dark) => (dark ? '#' : '.')).join(''));

describe('a QR code', () => {
    it('is the picture a reader takes for its text', () => {
        expect(drawn(qr('A'))).toEqual(letter);
    });

    it('grows with its text and stops where it can not', () => {
        const address = `otpauth://totp/Tollgate:ada%40example.com?secret=${'A'.repeat(32)}&issuer=Tollgate`;
        expect(qr(address)).toHaveLength(6 * 4 + 17);
        expect(qr('x'.repeat(666))).toHaveLength(20 * 4 + 17);
        expect(() => qr('x'.repeat(667))).toThrow('too long');
    });

    it('is drawn one square for each dark module', () => {
        const dark = letter.join('').split('#').length - 1;
        expect(qrPath(qr('A')).match(/M/g)).toHaveLength(dark);
    });
});
