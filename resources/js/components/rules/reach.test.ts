import { expect, test } from 'vite-plus/test';

import { counted, lanes } from './reach';

const project = (id: number, name: string, data_class: string, stopped: boolean) => ({ id, name, data_class, stopped });

test('a limit lets runs through up to its own class', () => {
    const shop = project(1, 'shop', 'internal', true);
    const site = project(2, 'site', 'public', false);
    const drawn = lanes({ limit: 'public', projects: [shop, site] });
    expect(drawn.map(({ name, open }) => [name, open])).toEqual([
        ['public', true],
        ['internal', false],
        ['confidential', false],
        ['restricted', false],
    ]);
    expect(drawn[0].projects).toEqual([site]);
    expect(drawn[1].projects).toEqual([shop]);
    expect(lanes({ limit: 'confidential', projects: [] }).map(({ open }) => open)).toEqual([true, true, true, false]);
});

test('two projects are named and more are counted', () => {
    const named = (...names: string[]) => counted(names.map((name) => ({ name })));
    expect(named('shop')).toBe('shop');
    expect(named('shop', 'site')).toBe('shop and site');
    expect(named('shop', 'site', 'vault')).toBe('3 projects');
});
