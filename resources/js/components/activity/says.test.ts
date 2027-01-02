import { describe, expect, it } from 'vite-plus/test';

import { type Entry, byDay, says } from './says';

const ada = { id: 1, name: 'Ada' };

const entry = (kind: string, detail: Record<string, unknown> = {}, rest: Partial<Entry> = {}): Entry => ({
    key: kind,
    at: '2026-12-24T10:00:00Z',
    about: null,
    kind,
    by: ada,
    approved_by: null,
    project: null,
    run: null,
    title: null,
    detail,
    ...rest,
});

describe('what someone did', () => {
    it('is said in words, with who it was about', () => {
        const role = { person: { id: 2, name: 'Grace' }, from: 'viewer', to: 'engineer' };
        expect(says(entry('person.role_changed', role))).toMatchObject({
            text: 'made Grace an engineer',
            more: 'Before: viewer',
        });
        expect(says(entry('person.invited', { person: { email: 'g@example.com' }, role: 'auditor' })).text).toBe(
            'asked g@example.com in as an auditor',
        );
    });

    it('names the plan someone said yes to, and leads to it', () => {
        expect(says(entry('wish.started', { wish: 7, tasks: 3 }))).toMatchObject({
            text: 'said yes to the plan for a wish, which starts its 3 tasks in order',
            href: '/wishes/7',
        });
        expect(says(entry('wish.started', { wish: 7, tasks: 1 })).text).toContain('which starts its task');
    });

    it('tells joining and leaving from letting in and removing', () => {
        expect(says(entry('person.joined', { person: ada, role: 'engineer' })).text).toBe('joined as an engineer');
        expect(says(entry('person.removed', { person: ada })).text).toBe('left');
        expect(says(entry('person.removed', { person: { id: 2, name: 'Grace' } })).text).toBe('removed Grace');
    });

    it('says whose token it is when someone else made or cancelled it', () => {
        const token = { token: { name: 'ci' }, person: ada };
        expect(says(entry('token.created', token)).text).toBe('made the API token ci');
        expect(says(entry('token.created', token, { by: null })).text).toBe('made the API token ci for Ada');
        expect(says(entry('token.cancelled', token)).text).toBe('cancelled their API token ci');
    });

    it('says which open security points somebody approved a change with', () => {
        const looked = (keys: string[]) => ({ security: { looked_at: keys } });
        expect(says(entry('approved', looked(['login.tries', 'login.hash']))).more).toBe(
            'They looked at the 2 security points that were open',
        );
        expect(says(entry('approval.recorded', looked(['login.tries']))).more).toBe(
            'They looked at the security point that was open',
        );
        expect(says(entry('approved', looked(['unchecked']))).more).toContain('Nobody could check');
        expect(says(entry('approved', looked([]))).more).toBeUndefined();
        expect(says(entry('approved')).more).toBeUndefined();
    });

    it('leads to the run it is about and quotes what they wrote', () => {
        expect(says(entry('declined', { reason: 'Too wide' }, { run: 7 }))).toMatchObject({
            more: 'Too wide',
            tone: 'no',
            href: '/runs/7',
        });
    });

    it('names only what changed in a project', () => {
        const from = { name: 'Shop', default_branch: 'main', image: 'php' };
        expect(says(entry('project.changed', { before: from, after: { ...from, name: 'Store' } })).text).toBe(
            'changed its name',
        );
        const hears = { sentry: null, pagerduty: null, datadog: 'service:shop' };
        expect(says(entry('project.changed', { before: hears, after: { ...hears, sentry: 'shop' } })).text).toBe(
            'changed what it hears from Sentry',
        );
    });

    it('says a new kind by its own name', () => {
        expect(says(entry('robot.greeted_us')).text).toBe('robot greeted us');
    });
});

describe('days', () => {
    it('hold what happened in them', () => {
        const now = new Date(2026, 11, 24, 18);
        const on = (day: number, hour: number) =>
            entry('stopped', {}, { at: new Date(2026, 11, day, hour).toISOString() });
        const days = byDay([on(24, 9), on(24, 1), on(23, 23), on(20, 12)], now);
        expect(days.map((one) => one.entries.length)).toEqual([2, 1, 1]);
        expect(days.slice(0, 2).map((one) => one.day)).toEqual(['Today', 'Yesterday']);
    });
});
