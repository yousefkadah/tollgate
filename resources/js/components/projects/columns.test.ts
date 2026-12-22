import { expect, test } from 'vite-plus/test';

import { columnsOf } from './columns';

const links = (...pairs: [number, number][]) =>
    pairs.map(([project_id, used_project_id], id) => ({ id, project_id, used_project_id, how: null }));
const ids = (projects: number[], ...pairs: [number, number][]) =>
    columnsOf(
        projects.map((id) => ({ id })),
        links(...pairs),
    ).map((column) => column.map((project) => project.id));

test('each project is to the right of everything it uses', () => {
    expect(ids([1, 2, 3, 4], [2, 1], [3, 2], [3, 1], [4, 1])).toEqual([[1], [2, 4], [3]]);
});

test('projects that use each other in a circle are still placed once each', () => {
    const columns = ids([1, 2, 3], [1, 2], [2, 3], [3, 1]);
    expect(columns.flat().sort((a, b) => a - b)).toEqual([1, 2, 3]);
    expect(columns.every((column) => column.length > 0)).toBe(true);
});
