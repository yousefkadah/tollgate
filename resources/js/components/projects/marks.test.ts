import { describe, expect, it } from 'vite-plus/test';

import { COLORS, marksOf } from './marks';

const named = (names: string[], organization_id = 1) =>
    names.map((name, index) => ({ id: index + 1, name, organization_id }));
const letters = (names: string[]) => [...marksOf(named(names)).values()].map((mark) => mark.letters);

describe('the marks of projects', () => {
    it('are made of the letters people would pick', () => {
        expect(letters(['garage-api', 'billing', 'myWebApp', 'shop_api v2'])).toEqual(['GA', 'BI', 'MW', 'SA']);
        expect(letters(['חנות ראשית'])).toEqual(['חר']);
    });

    it('differ within an organization, however alike the names are', () => {
        const names = ['garage-api', 'garage-api-old', 'garage-admin', 'g', 'g', '---', '***'];
        const found = letters(names);
        expect(new Set(found).size).toBe(names.length);
        const many = Array.from({ length: 200 }, () => 'aa');
        expect(new Set(letters(many)).size).toBe(200);
    });

    it('stay the same when a project is added, and whatever order they come in', () => {
        const before = named(['shop', 'site']);
        const after = [...before, { id: 3, name: 'shopfront', organization_id: 1 }];
        const marks = marksOf(after.reverse());
        for (const [id, mark] of marksOf(before)) expect(marks.get(id)).toEqual(mark);
    });

    it('do not depend on what else a person may see', () => {
        const mine = named(['shop', 'site'], 1);
        const other = [{ id: 9, name: 'shop', organization_id: 2 }];
        const both = marksOf([...mine, ...other]);
        expect(both.get(9)).toEqual(marksOf(other).get(9));
        expect(both.get(1)).toEqual(marksOf(mine).get(1));
    });

    it('have letters that stand out from every color', () => {
        const light = (hex: string) => {
            const [r, g, b] = [1, 3, 5].map((at) => {
                const part = parseInt(hex.slice(at, at + 2), 16) / 255;
                return part <= 0.03928 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
            });
            return 0.2126 * r + 0.7152 * g + 0.0722 * b;
        };
        for (const color of COLORS) expect(1.05 / (light(color) + 0.05), color).toBeGreaterThanOrEqual(4.5);
        expect(new Set(COLORS).size).toBe(COLORS.length);
    });
});
