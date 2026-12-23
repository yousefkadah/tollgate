import { describe, expect, it } from 'vite-plus/test';

import type { ListedProject } from '../../types';
import { about, follows, isShared, landing, offered, waits } from './choice';

const listed = (id: number, name: string, more: Partial<ListedProject> = {}): ListedProject => ({
    id,
    name,
    organization_id: 1,
    organization: 'Acme',
    team: null,
    code_host: 'local',
    removed: false,
    waiting: 0,
    more: false,
    running: 0,
    ...more,
});

describe('the address of a chosen project', () => {
    it('keeps what else the address says', () => {
        expect(about('/runs', 4)).toBe('/runs?project=4');
        expect(about('/runs?show=done&project=2', 4)).toBe('/runs?show=done&project=4');
        expect(about('/runs', 'all')).toBe('/runs?project=all');
        expect(about('/runs', null)).toBe('/runs');
    });

    it('is only for lists that can follow it', () => {
        expect(follows('/runs?show=done')).toBe(true);
        expect(follows('/runs/12')).toBe(false);
        expect(isShared('/routes')).toBe(true);
        expect(isShared('/projects/4/edit')).toBe(false);
        expect(isShared('/runs')).toBe(false);
    });

    it('leads from a page about one thing to the list it is on', () => {
        expect(landing('/runs/12')).toBe('/runs');
        expect(landing('/runs?show=done&project=2')).toBe('/runs?show=done');
        expect(landing('/runs/create?project_id=2&suggestion=1')).toBe('/runs/create');
        expect(landing('/rule-versions/3')).toBe('/rule-sets');
        expect(landing('/rule-sets/3/versions/create?turn_on=x')).toBe('/rule-sets');
        expect(landing('/metrics?days=7')).toBe('/metrics?days=7');
        expect(landing('/routes')).toBe('/routes');
        expect(landing('/projects/4/edit')).toBe('/dashboard');
    });
});

describe('what the switcher offers', () => {
    const projects = [
        listed(1, 'attic'),
        listed(2, 'shop', { team: 'Sales', running: 1 }),
        listed(3, 'site', { waiting: 2 }),
        listed(4, 'zoo'),
    ];

    it('starts with the pinned, then with what needs a person', () => {
        const names = (pins: number[]) => offered(projects, '', pins).map((project) => project.name);
        expect(names([])).toEqual(['site', 'shop', 'attic', 'zoo']);
        expect(names([4])).toEqual(['zoo', 'site', 'shop', 'attic']);
    });

    it('is found by its organization only when there are several', () => {
        expect(offered(projects, 'acme', [])).toEqual([]);
        const both = [...projects, listed(9, 'lab', { organization_id: 2, organization: 'Beta' })];
        expect(offered(both, 'beta', []).map((project) => project.id)).toEqual([9]);
    });

    it('is found by name and by team', () => {
        expect(offered(projects, 'SALES sh', []).map((project) => project.id)).toEqual([2]);
        expect(offered(projects, 'nothing', [])).toEqual([]);
    });
});

describe('how much waits', () => {
    it('is added up, with a plus when there is more than was looked at', () => {
        const quiet = listed(1, 'shop', { waiting: 2 });
        expect(waits([])).toBe('0');
        expect(waits([quiet, listed(2, 'site', { waiting: 1 })])).toBe('3');
        expect(waits([quiet, listed(2, 'site', { waiting: 48, more: true })])).toBe('50+');
    });
});
