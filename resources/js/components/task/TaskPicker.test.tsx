import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import { Tasks } from './TaskPicker';
import type { Open, OpenTask } from './tasks';

const task: OpenTask = {
    reference: 'desk-tickets#41',
    title: 'Fees are doubled at midnight',
    status: 'in progress',
    priority: null,
    assignee: null,
    project: 'Billing',
    due: '2020-01-31',
    run: { id: 12, status: 'awaiting_approval' },
};

const page = (open: Partial<Open>, query = '', chosen: string | null = null) =>
    renderToStaticMarkup(
        <Tasks
            list="desk-tickets"
            open={{ tasks: [task], more: false, ...open }}
            query={query}
            chosen={chosen}
            pick={() => {}}
        />,
    ).replace(/<!-- -->/g, '');

test('a task says how far it is, and which run already works on it', () => {
    const shown = page({});
    for (const words of ['Fees are doubled at midnight', '#41', 'in progress', 'Nobody yet', 'Billing']) {
        expect(shown).toContain(words);
    }
    expect(shown).toContain('Was due 2020-01-31');
    expect(shown).toMatch(/href="\/runs\/12".*Run 12.*Waiting for a person/);
    expect(shown).toContain('aria-pressed="false"');
    expect(page({}, '', task.reference)).toContain('aria-pressed="true"');
});

test('what isn’t shown can be loaded by its number', () => {
    expect(page({}, '99')).toMatch(/<button.*Load <span[^>]*>desk-tickets#99</);
    expect(page({}, 'nothing like it')).toContain('Try other words, or type a number.');
    expect(page({ tasks: [] })).toContain('Nothing is open here.');
    expect(page({})).not.toContain('There are more');
    expect(page({ more: true })).toContain('There are more than your system lists at once.');
});
