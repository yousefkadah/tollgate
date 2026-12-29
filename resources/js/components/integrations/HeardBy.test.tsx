import { expect, test } from 'vite-plus/test';

import { listedProject, onPage } from '../onPage';
import type { Source } from '../projects/hears';
import HeardBy from './HeardBy';

const projects = [
    listedProject(4, 'Shop'),
    listedProject(5, 'Depot'),
    listedProject(6, 'Attic', { removed: true }),
    listedProject(7, 'Elsewhere', { organization_id: 2 }),
];
const asked = (source: Source, hearing: number[]) =>
    onPage(<HeardBy source={source} organization={1} projects={hearing.map((id) => ({ id }))} />, { projects });

test('a service no project hears from yet asks which project it is for', () => {
    const page = asked('sentry', []);
    expect(page).toContain('Which of your projects is it for?');
    expect(page).toContain('Press one, then choose its Sentry project.');
    expect(asked('pagerduty', [])).toContain('Press one, then choose its service at PagerDuty.');
    // The press opens the choice on the project's own page.
    expect(page).toContain('href="/projects/4/edit?signals=sentry#signals"');
    expect(page).toContain('href="/projects/5/edit?signals=sentry#signals"');
    expect(page).not.toContain('Attic');
    expect(page).not.toContain('Elsewhere');
});

test('the others wait behind a line once one hears from it', () => {
    const page = asked('sentry', [4]);
    expect(page).not.toContain('Which of your projects');
    expect(page).toContain('Use it for another project');
    expect(page).toContain('/projects/5/edit');
    expect(page).not.toContain('/projects/4/edit');
    expect(asked('sentry', [4, 5])).toBe('');
    expect(onPage(<HeardBy source="sentry" organization={3} projects={[]} />, { projects })).toContain(
        'There is no project yet.',
    );
});
