import { describe, expect, it } from 'vite-plus/test';

import { onPage } from '../onPage';
import { Account, Options } from './Account';

const grace = { id: 1, name: 'Grace Hopper', email: 'grace@acme.test' };

describe('the person at the foot of the menu', () => {
    it('shows who is logged in, and keeps the rest behind three dots', () => {
        const shown = onPage(<Account user={grace} look="whole" />);

        expect(shown).toContain('Grace Hopper');
        expect(shown).toContain('grace@acme.test');
        expect(shown).toContain('aria-expanded="false"');
        expect(shown).not.toContain('Your accounts');
        expect(shown).not.toContain('Log out');
    });

    it('offers the three things about the person', () => {
        const shown = onPage(<Options user={grace} look="whole" close={() => {}} />);

        expect(shown).toContain('href="/accounts"');
        expect(shown).toContain('href="/you"');
        expect(shown).toContain('action="/logout"');
        expect(shown.match(/<li/g)).toHaveLength(3);
    });

    it('marks the page the person is on', () => {
        const shown = onPage(<Options user={grace} look="whole" close={() => {}} />, { url: '/you?from=people' });

        expect(shown).toMatch(/href="\/you"[^>]*aria-current="page"|aria-current="page"[^>]*href="\/you"/);
        expect(shown.match(/aria-current/g)).toHaveLength(1);
    });

    it('opens beside the menu, and above the name on a phone', () => {
        expect(onPage(<Options user={grace} look="fits" close={() => {}} />)).toContain('left-full');
        expect(onPage(<Options user={grace} look="whole" close={() => {}} />)).not.toContain('absolute');
    });
});
