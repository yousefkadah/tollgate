import { expect, test } from 'vite-plus/test';

import { onPage } from '../onPage';
import { Tickets } from './TicketList';
import type { Open, OpenTicket, Tracker } from './tickets';

const own: Tracker = {
    provider: 'own_system',
    name: 'Desk',
    connected: true,
    lists: ['desk-tickets'],
    one_press: null,
};
const jira: Tracker = { provider: 'jira', name: 'Jira', connected: true, lists: [], one_press: 'back' };

const ticket: OpenTicket = {
    reference: 'desk-tickets#41',
    title: 'Fees are doubled at midnight',
    status: 'in progress',
    priority: null,
    assignee: null,
    taken: false,
    project: 'Billing',
    due: '2020-01-31',
    run: { id: 12, status: 'awaiting_approval' },
};

const page = (open: Partial<Open>, query = '', chosen: string | null = null, tracker = own) =>
    onPage(
        <Tickets
            tracker={tracker}
            before={tracker === own ? 'desk-tickets#' : ''}
            open={{ tickets: [ticket], more: false, only: null, ...open }}
            query={query}
            chosen={chosen}
            pick={() => {}}
        />,
    );

test('a ticket says how far it is, and which run already works on it', () => {
    const shown = page({});
    for (const words of ['Fees are doubled at midnight', '#41', 'in progress', 'Nobody yet', 'Billing']) {
        expect(shown).toContain(words);
    }
    expect(shown).toContain('Was due 2020-01-31');
    expect(shown).toMatch(/href="\/runs\/12".*Run 12.*Waiting for a person/);
    expect(shown).toContain('aria-pressed="false"');
    expect(page({}, '', ticket.reference)).toContain('aria-pressed="true"');
});

test('a ticket counts as free only if its tracker says so', () => {
    const having = (more: Partial<OpenTicket>) => page({ tickets: [{ ...ticket, ...more }] });
    expect(having({ assignee: 'Ada', taken: true })).toContain('>Ada<');
    expect(having({ taken: true })).toContain('Somebody has it');
    expect(having({ taken: null })).not.toMatch(/Nobody yet|Somebody has it/);
});

test('what isn’t shown can be loaded by its number', () => {
    expect(page({}, '99')).toMatch(/<button.*Load <span[^>]*>desk-tickets#99</);
    expect(page({}, 'nothing like it')).toContain('Try other words, or type a number.');
    expect(page({ tickets: [] })).toContain('Nothing is open here.');
    expect(page({})).not.toContain('There are more');
    expect(page({ more: true })).toContain('Not all of them are listed here.');
});

test('whoever isn’t shown everything is told why', () => {
    expect(page({ only: ['ENG', 'OPS', 'WEB'] }, '', null, jira)).toContain('You see the tickets of ENG, OPS and WEB,');
    const none = page({ tickets: [], only: [] }, '', null, jira);
    expect(none).toContain('No work here has come from Jira yet');
    expect(none).toContain('such as ENG-12');
    expect(none).not.toContain('Nothing is open here.');
    expect(page({ tickets: [], only: [] }, 'eng-7', null, jira)).toMatch(/Load <span[^>]*>ENG-7</);
});
