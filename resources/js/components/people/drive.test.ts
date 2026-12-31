import { describe, expect, it } from 'vite-plus/test';

import { drive, drivers, stops } from './drive';

describe('the road of signing in with a company account', () => {
    it('stops a new colleague until somebody gives them a role', () => {
        expect(drive('github', 'new', false, 12)).toMatchObject({ at: 2, known: true, role: false });
        expect(drive('github', 'new', true, 12)).toMatchObject({ at: 3, role: true });
    });

    it('stops someone who left at the company’s gate, whatever role they had', () => {
        for (const given of [false, true]) {
            const stopped = drive('microsoft', 'left', given, 8);
            expect(stopped).toMatchObject({ at: 1, known: false });
            expect(stopped.says).toContain('within 8 hours');
        }
    });

    it('ends every drive at one of its stops', () => {
        for (const { key } of drivers) expect(stops('github')[drive('github', key, false, 12).at]).toBeDefined();
    });
});
