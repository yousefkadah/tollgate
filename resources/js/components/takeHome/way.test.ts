import { expect, test } from 'vite-plus/test';

import type { StepState } from '../../types';
import {
    type Home,
    type HomeKey,
    type Host,
    aboutForm,
    aboutWhole,
    current,
    explain,
    headline,
    hostNames,
    isHome,
    labelOf,
    named,
    toForm,
    wayOf,
} from './way';

const home = (done: number, keys: HomeKey[] = ['folder', 'committed', 'pushed', 'merged']): Home => ({
    steps: keys.map((key, index) => ({
        key,
        state: (index < done ? 'done' : index === done ? 'current' : 'waiting') as StepState,
    })),
    branch: 'tollgate/run-7',
    target: 'develop',
    remote: 'origin',
    host: 'github',
    unlike: [],
    unstaged: false,
    next: null,
    whole: null,
    back: null,
    unread: null,
});

test('it says one next thing at a time, and is done in the end', () => {
    expect([0, 1, 2, 3, 4].map((done) => current(home(done)))).toEqual([
        'folder',
        'committed',
        'pushed',
        'merged',
        null,
    ]);
    const titles = [0, 1, 2, 3, 4].map((done) => headline(home(done), true));
    expect(new Set(titles).size).toBe(5);
    expect(titles[4]).toBe('Done. The change is in develop');
    expect([3, 4].map((done) => isHome(home(done)))).toEqual([false, true]);
    // A folder that can't be read is not a change that is home.
    expect(isHome({ ...home(0), steps: [] })).toBe(false);
});

test('a colleague is told how far it is, and nothing about a folder of theirs', () => {
    for (const done of [0, 1, 2, 3]) {
        const says = headline(home(done), false);
        expect(says).toContain('Next it');
        expect(says).not.toContain('your');
    }
    expect(headline(home(4), false)).toBe(headline(home(4), true));
});

test('merged in the folder first, the branch it went to is pushed', () => {
    const alone = home(3, ['folder', 'committed', 'merged', 'pushed']);
    expect(headline(alone, true)).toBe('It’s in develop. Push it');
    expect(explain(alone, 'pushed')).toContain('Sends develop to GitHub');
    expect(explain(home(2), 'pushed')).toContain('Sends the branch to GitHub');
    expect(explain(home(1), 'committed')).toContain('Until then it is only staged');
    // Edits saved in the folder are no commit yet, and not even staged for one.
    expect(explain({ ...home(1), unstaged: true }, 'committed')).toContain('doesn’t have all of it staged yet');
});

test('the button promises a form, and beside it stands what creates the request', () => {
    for (const host of Object.keys(hostNames) as Host[]) {
        // Someone took the open form for the request itself, and waited for a merge that couldn't come.
        expect(toForm(host)).toBe(`Open the form on ${hostNames[host]}`);
        expect(aboutForm(host)).toContain('only a form');
        expect(aboutForm(host)).toMatch(/until you press “Create.*” there/);
    }
    expect(aboutForm('github')).toContain('no pull request');
    expect(aboutForm('gitlab')).toContain('no merge request');
});

test('a server without a known name is called by the name of the remote', () => {
    expect(labelOf({ ...home(2), host: null }, 'pushed')).toEqual(['Pushed', 'To origin']);
});

test('the way turns off the main road and joins it where the change is merged', () => {
    for (const width of [300, 700, 1040]) {
        const { stops, path } = wayOf(['folder', 'committed', 'pushed', 'merged'], width);
        const [folder, committed, pushed, merged] = stops;
        expect(folder.y).toBe(committed.y);
        expect(committed.y).toBe(pushed.y);
        expect(merged.y).toBeGreaterThan(pushed.y);
        expect(stops.map((stop) => stop.at)).toEqual(stops.map((stop) => stop.at).sort((a, b) => a - b));
        for (const { x, at } of stops) {
            expect(x).toBeGreaterThan(0);
            expect(x).toBeLessThan(width);
            expect(at).toBeGreaterThan(0);
            expect(at).toBeLessThan(1);
        }
        expect(path).not.toContain('NaN');
    }
    // A step stands below its stop, a quarter of the picture each.
    expect(wayOf(['folder', 'committed', 'pushed', 'merged'], 800).stops.map(({ x }) => x)).toEqual([
        100, 300, 500, 700,
    ]);
    const { stops } = wayOf(['folder', 'committed', 'merged', 'pushed'], 800);
    expect(stops[3].y).toBe(stops[2].y);
    // Nowhere to merge it: it stays on its own road.
    expect(new Set(wayOf(['folder', 'committed'], 800).stops.map(({ y }) => y)).size).toBe(1);
});

test('many files are counted', () => {
    expect(named(['a', 'b'])).toBe('a, b');
    expect(named(['a', 'b', 'c', 'd', 'e', 'f'])).toBe('a, b, c, d and 2 more');
});

test('the one command says that it asks first, and what it does once the request is there', () => {
    for (const done of [0, 1, 2]) expect(aboutWhole(home(done))).toContain('asks before');
    expect(aboutWhole(home(3))).toContain('back to develop');
    expect(aboutWhole(home(3))).toContain('asks GitHub');
    // Without a remote nobody is there to ask.
    expect(aboutWhole({ ...home(2, ['folder', 'committed', 'merged']), remote: null, host: null })).toContain(
        'asks before',
    );
});
