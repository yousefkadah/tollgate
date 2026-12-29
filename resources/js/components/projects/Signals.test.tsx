import { describe, expect, it } from 'vite-plus/test';

import type { Project } from '../../types';
import { onPage } from '../onPage';
import type { Asked, Heard, Hears, Listed, Source } from './hears';
import Signals from './Signals';

const project: Project = {
    id: 4,
    organization_id: 3,
    name: 'Shop',
    code_host: 'local',
    integration_id: null,
    repo: '/code/shop',
    default_branch: 'main',
    image: 'node',
    agent_command: [],
    removed_at: null,
};
const rules = (state: Asked['state'], more: Partial<Asked> = {}) => ({
    rules: { state, version: null, missing: [], blocked: [], ...more },
});
const none = (source: Source): Heard => ({
    source,
    connected: false,
    problem: null,
    place: null,
    called: null,
    ...rules('silent'),
    waiting: 0,
});
const shut = {
    kind: 'test',
    says: 'A regression test would go to tests/**, which “Everywhere” protects.',
    rule_set: 5,
    tests_only: true,
} as const;
const page = (
    first: Partial<Heard>,
    {
        url = '/projects/4/edit',
        listed,
        ruleSet = 9,
        looked = null,
    }: { url?: string; listed?: Listed; ruleSet?: number | null; looked?: Hears['looked'] } = {},
) =>
    onPage(
        <Signals
            project={project}
            hears={{
                sources: [{ ...none('sentry'), ...first }, none('pagerduty'), none('datadog')],
                rule_set: ruleSet,
                looked,
            }}
            listed={listed}
        />,
        { url },
    );

/** The words on the strong buttons and links: what a person is asked to do next. */
const next = (html: string) =>
    [...html.matchAll(/<(?:a|button)[^>]*class="[^"]*bg-sign [^"]*"[^>]*>(.*?)<\/(?:a|button)>/g)].map(([, inside]) =>
        inside.replace(/<[^>]*>/g, ''),
    );
const text = (html: string) => html.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ');

describe('what a project hears from', () => {
    it('starts with the services to connect', () => {
        const html = page({});
        for (const [source, name] of [
            ['sentry', 'Sentry'],
            ['pagerduty', 'PagerDuty'],
            ['datadog', 'Datadog'],
        ]) {
            // For the organization this project is in, which may not be the first one there.
            expect(html).toContain(`href="/integrations?organization=3&amp;connect=${source}"`);
            expect(html).toContain(`Connect ${name}`);
        }
        expect(html).not.toContain('<li');
    });

    it('shows one next step at a time until Tollgate listens', () => {
        const connected = { connected: true };
        const chosen = { ...connected, place: 'shop' };
        expect(next(page(connected))).toEqual(['Choose the Sentry project']);
        const gone = page({ ...chosen, problem: 'Sentry is gone.' });
        expect(next(gone)).toEqual(['Connect it again']);
        expect(gone).toContain('href="/integrations?organization=3&amp;connect=sentry"');
        expect(next(page({ place: 'shop' }))).toEqual(['Connect Sentry']);
        expect(next(page(chosen))).toEqual(['Ask for it in the rules']);
        expect(page(chosen)).toContain('href="/rule-sets/9/versions/create?turn_on=sentry"');
        expect(page(chosen, { ruleSet: null })).toContain('href="/rule-sets"');
        const waits = page({ ...chosen, ...rules('waits', { version: { id: 7, number: 2 } }) });
        expect(next(waits)).toEqual(['Read version 2']);
        expect(waits).toContain('href="/rule-versions/7"');
        expect(text(waits)).toContain('Version 2 of your rules asks for it. Tollgate begins once it is approved.');
        expect(next(page({ ...chosen, ...rules('unread') }))).toEqual(['Look at the rules']);
        const listens = { ...chosen, ...rules('open') };
        expect(next(page(listens))).toEqual([]);
        expect(next(page({ ...listens, waiting: 1 }))).toEqual(['Read 1 proposal']);
        expect(next(page({ ...listens, waiting: 3 }))).toEqual(['Read 3 proposals']);
        expect(page({ ...listens, waiting: 3 })).toContain('href="/improvements?project=4"');
    });

    it('says what keeps a proposal from being written, and leads to those rules', () => {
        const chosen = { connected: true, place: 'shop' };
        const closed = page({ ...chosen, ...rules('closed', { blocked: [shut] }) });
        expect(text(closed)).toContain(`Your rules ask for it, but something is in the way. ${shut.says}`);
        expect(text(closed)).toContain('Your rules : next');
        expect(next(closed)).toEqual(['Let a test writer in']);
        expect(closed).toContain('href="/rule-sets/5/versions/create?turn_on=test_writer"');
        // One that waits for approval wouldn't change that, and the form goes on from it.
        const later = rules('closed', { version: { id: 7, number: 2 }, blocked: [{ ...shut, tests_only: false }] });
        const still = page({ ...chosen, ...later });
        expect(text(still)).toContain(
            `Version 2 of your rules asks for it, but something would still be in the way. ${shut.says}`,
        );
        expect(next(still)).toEqual(['Change the rules']);
        expect(still).toContain('href="/rule-sets/5/versions/create?from=waiting"');
        // What was proposed before can still be read.
        const read = page({ ...chosen, ...rules('closed', { blocked: [shut] }), waiting: 2 });
        expect(next(read)).toEqual(['Let a test writer in']);
        expect(read).toMatch(/href="\/improvements\?project=4"[^>]*>Read 2 proposals</);
    });

    it('says what else could come from there once something does', () => {
        const listens = { connected: true, place: 'shop' };
        const half = page({
            ...listens,
            ...rules('open', { missing: ['doc'], blocked: [shut], version: { id: 7, number: 2 } }),
        });
        expect(text(half)).toContain(`${shut.says} Let a test writer in`);
        expect(text(half)).toContain('Your rules don’t ask for runbooks. Ask for them too');
        expect(half).toContain('href="/rule-sets/9/versions/create?turn_on=sentry"');
        expect(text(half)).toContain(
            'Version 2 of your rules asks for more from here, and waits for approval. Read version 2',
        );
        // None of it is in the way of what does come.
        expect(next(half)).toEqual([]);
        expect(text(half)).toContain('Your rules ask for it : done');
        expect(page({ ...listens, ...rules('open') })).not.toContain('Ask for them too');
    });

    it('says to a screen reader how far it is', () => {
        const how = text(page({ connected: true, place: 'shop' }));
        expect(how).toContain('Connected : done Sentry project chosen : done Your rules : next');
        expect(text(page({ connected: true, ...rules('open') }))).toContain(
            'Connected : done Sentry project : next Your rules ask for it : done',
        );
        expect(text(page({ connected: true, problem: 'Gone.' }))).toContain(
            'Connection : next Sentry project : not yet Your rules : not yet',
        );
    });

    it('looks now only where there is something to look at', () => {
        expect(page({ connected: true, place: 'shop' })).not.toContain('Look now');
        expect(page({ connected: true, place: 'shop', ...rules('closed') })).not.toContain('Look now');
        expect(page({ connected: true, place: 'shop', ...rules('open') })).toContain('Look now');
    });

    it('says when it last looked, and what it couldn’t read then', () => {
        const listens = { connected: true, place: 'shop', ...rules('open') };
        const hourly = 'Tollgate looks by itself every hour.';
        expect(text(page(listens))).toContain(hourly);
        const at = new Date(Date.now() - 12 * 60_000).toISOString();
        const looked = (read: Source[], unread: Source[]) => ({ looked: { at, read, unread } });
        const well = page(listens, looked(['sentry'], ['datadog']));
        expect(text(well)).toContain('Tollgate looked 12 min ago, and looks by itself every hour.');
        expect(well).not.toContain('role="alert"');
        const failed = looked(['pagerduty'], ['sentry']);
        expect(page(listens, failed)).toMatch(
            /role="alert"[^>]*>Sentry couldn’t be read in full 12 min ago, so something may be missing\./,
        );
        expect(text(page(listens, failed))).toContain(hourly);
        // It is connected all the same, and what was proposed before still waits.
        expect(text(page(listens, failed))).toContain('Connected : done');
        expect(next(page({ ...listens, waiting: 2 }, failed))).toEqual(['Read 2 proposals']);
        expect(page({ ...listens, ...rules('silent') }, failed)).not.toContain('role="alert"');
        // The last look was before this one was asked for.
        expect(text(page(listens, looked(['pagerduty'], [])))).toContain(hourly);
    });

    it('says why it stopped, and what PagerDuty calls the service', () => {
        expect(page({ connected: true, place: 'shop', problem: 'Sentry is gone.' })).toMatch(
            /role="alert"[^>]*>Sentry is gone\.</,
        );
        const named = text(page({ connected: true, place: 'PT4KHLK', called: 'Checkout' }));
        expect(named).toContain('Checkout');
        expect(named).not.toContain('PT4KHLK');
    });
});

describe('choosing', () => {
    const listed: Listed = {
        source: 'sentry',
        places: [
            { id: 'admin', name: 'Admin' },
            { id: 'shop', name: 'Shop' },
        ],
        problem: null,
    };
    const asked = { url: '/projects/4/edit?signals=sentry#signals', listed };

    it('opens from an address, asks the service first, and has its own project on top', () => {
        expect(text(page({ connected: true }, { url: asked.url }))).toContain('Asking Sentry');
        const html = page({ connected: true }, asked);
        expect(text(html)).toContain('Which Sentry project is Shop?');
        expect(text(html)).toMatch(/Shop Same name .*Admin/);
        // The choice itself is the next step now.
        expect(next(html)).toEqual([]);
    });

    it('is not offered for a service that is gone', () => {
        expect(page({ place: 'shop' }, asked)).not.toContain('Which Sentry project');
    });

    it('keeps what else could come from there for later too', () => {
        const half = { connected: true, place: 'admin', ...rules('open', { missing: ['doc'] }) };
        expect(page(half)).toContain('Ask for them too');
        expect(page(half, asked)).not.toContain('Ask for them too');
    });

    it('marks the one it hears from now, and leaves the rest for later', () => {
        const html = page({ connected: true, place: 'admin' }, asked);
        expect(html).toMatch(/aria-current="true"[^>]*><span[^>]*><span[^>]*>Admin</);
        expect(text(html)).toContain('Admin Now');
        for (const later of ['Ask for it in the rules', 'Until your rules ask', 'Stop hearing from it']) {
            expect(html).not.toContain(later);
            expect(page({ connected: true, place: 'admin' })).toContain(later);
        }
    });

    it('has a field to find one only where there are many', () => {
        expect(page({ connected: true }, asked)).not.toContain('type="search"');
        const places = Array.from({ length: 9 }, (_, index) => ({ id: `p${index}`, name: `P${index}` }));
        expect(page({ connected: true }, { ...asked, listed: { ...listed, places } })).toContain('type="search"');
    });

    it('says why nothing is listed', () => {
        const silent = { ...listed, places: [], problem: 'Sentry didn’t answer.' };
        const html = page({ connected: true }, { ...asked, listed: silent });
        expect(html).toMatch(/role="alert"[^>]*>Sentry didn’t answer\.</);
        expect(html).toContain('Ask again');
        expect(html).not.toContain('lists nothing');
        expect(page({ connected: true }, { ...asked, listed: { ...listed, places: [] } })).toContain(
            'Sentry lists nothing for the account it is connected with.',
        );
        // Another service's list says nothing about this one.
        expect(text(page({ connected: true }, { ...asked, listed: { ...listed, source: 'datadog' } }))).toContain(
            'Asking Sentry',
        );
    });
});
