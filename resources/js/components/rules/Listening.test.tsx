import { expect, test } from 'vite-plus/test';

import { listedProject, onPage } from '../onPage';
import Listening from './Listening';

test('rules in force lead to the projects that hear from production', () => {
    const projects = [listedProject(4, 'Shop'), listedProject(5, 'Depot')];
    const page = onPage(<Listening projects={[{ id: 4, name: 'Shop' }]} />, { projects });
    expect(page).toContain('href="/projects/4/edit#signals"');
    expect(page).not.toContain('Depot');
    expect(onPage(<Listening projects={[]} />, { projects })).toBe('');
});
