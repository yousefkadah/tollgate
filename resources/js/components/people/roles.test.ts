import { describe, expect, it } from 'vite-plus/test';

import { aRole, initials, wayIn } from './roles';

describe('the way in', () => {
    it('waits for a second person only where one is needed', () => {
        expect(wayIn('engineer', true)[1]).toMatchObject({ key: 'second', waits: true });
        expect(wayIn('viewer', false)[1]).toMatchObject({ key: 'second', skipped: true });
    });
});

describe('words for people', () => {
    it('uses the right article', () => {
        expect(aRole('engineer')).toBe('an engineer');
        expect(aRole('auditor')).toBe('an auditor');
        expect(aRole('viewer')).toBe('a viewer');
        expect(aRole('chief_engineer')).toBe('a chief engineer');
    });

    it('makes two letters of any name', () => {
        expect(initials('Grace Hopper')).toBe('GH');
        expect(initials('Ada')).toBe('AD');
        expect(initials('  Jean  Bartik Jennings ')).toBe('JJ');
        expect(initials('X')).toBe('X');
        expect(initials('')).toBe('?');
    });
});
