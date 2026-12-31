import { describe, expect, it } from 'vite-plus/test';

import { drive, drivers, stops } from './drive';

describe('the road of the sign-in with Microsoft', () => {
    it('stops a new colleague until somebody gives them a role', () => {
        expect(drive('new', false, 12)).toMatchObject({ at: 2, microsoft: true, role: false });
        expect(drive('new', true, 12)).toMatchObject({ at: 3, role: true });
    });

    it('stops someone who left at Microsoft, whatever role they had', () => {
        for (const given of [false, true]) {
            const stopped = drive('left', given, 8);
            expect(stopped).toMatchObject({ at: 1, microsoft: false });
            expect(stopped.says).toContain('within 8 hours');
        }
    });

    it('ends every drive at one of its stops', () => {
        for (const { key } of drivers) expect(stops[drive(key, false, 12).at]).toBeDefined();
    });
});
