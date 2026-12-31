import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import type { Working } from '../ownComputer/words';
import { FillsItIn } from './LetClaude';
import { type Preparation, Preparing, happens, preparationSteps } from './Preparing';

const plain = (page: string) => page.replace(/<!-- -->/g, '');

const reading: Working = {
    run: 7,
    title: null,
    plans: false,
    since: '2026-12-31T10:00:00Z',
    steps: [{ does: 'reads', what: '.github/workflows/ci.yml' }],
    read: 1,
    changed: [],
    says: null,
};

const preparation = (given: Partial<Preparation>): Preparation => ({
    id: 7,
    name: 'shop',
    folder: null,
    code_host: 'github',
    host_repo: 'acme/shop',
    integration_id: 3,
    attempt: 1,
    at_work: true,
    since: '2026-12-31T10:00:00Z',
    stopping: false,
    waits_for: null,
    agents: [],
    doing: null,
    builds: true,
    suggestion_id: null,
    problem: null,
    said: null,
    ...given,
});

const card = (given: Partial<Preparation>) =>
    plain(renderToStaticMarkup(<Preparing organization={1} preparations={[preparation(given)]} />));

const states = (given: Partial<Preparation>) =>
    preparationSteps(preparation(given)).map(({ label, state }) => `${label}: ${state}`);

test('it shows how far a project has got', () => {
    expect(states({ agents: [reading] })).toEqual([
        'Claude reads: current',
        'Image: waiting',
        'Checks: waiting',
        'Broken code: waiting',
        'You add it: waiting',
    ]);
    expect(states({ doing: 'checks' })).toEqual([
        'Claude reads: done',
        'Image: done',
        'Checks: current',
        'Broken code: waiting',
        'You add it: waiting',
    ]);
    // A ready image needs no building.
    expect(states({ doing: 'broken_code', builds: false })).toEqual([
        'Claude reads: done',
        'Checks: done',
        'Broken code: current',
        'You add it: waiting',
    ]);
    // What failed goes back to Claude, so the steps after it are ahead again.
    expect(states({ attempt: 2, agents: [reading] })[1]).toBe('Image: waiting');
    expect(happens(preparation({ attempt: 2, agents: [reading] }))).toContain('this is number 2');
    expect(states({ waits_for: 'api' })[0]).toBe('Claude reads: waiting');
    expect(happens(preparation({ waits_for: 'api' }))).toContain('once api is done');
});

test('one at work shows what Claude reads and can be stopped', () => {
    const page = card({ agents: [reading] });
    expect(page).toContain('acme/shop');
    expect(page).toContain('ci.yml');
    expect(page).toMatch(/Stop<span[^>]*> shop</);
    expect(page).not.toContain('Try again');
});

test('one that ended says why, and starts again from what there is', () => {
    const page = card({ at_work: false, problem: 'Claude Code isn’t signed in.', said: 'Please run /login' });
    expect(page).toContain('Claude Code isn’t signed in.');
    expect(page).toContain('Please run /login');
    expect(page).toContain('name="repo" value="acme/shop"');
    expect(page).toContain('name="host" value="github"');
    expect(page).toContain('name="integration_id" value="3"');
    expect(card({ at_work: false, folder: '/code/shop' })).toContain('name="repo" value="/code/shop"');
    expect(card({ at_work: false, folder: '/code/shop' })).toContain('name="host" value="local"');
    const goesOn = card({ at_work: false, suggestion_id: 4 });
    expect(goesOn).toContain('name="suggestion_id" value="4"');
    expect(goesOn).not.toContain('name="repo"');
});

test('the form offers Claude first, and says when Tollgate has no guess', () => {
    const offer = (known: boolean) =>
        plain(
            renderToStaticMarkup(
                <FillsItIn
                    organization={1}
                    sent={{ host: 'github', repo: 'acme/app', integration_id: 3 }}
                    known={known}
                    self={() => {}}
                />,
            ),
        );
    expect(offer(true)).toContain('Let Claude fill this in');
    expect(offer(true)).toContain('Fill it in yourself');
    expect(offer(true)).toContain('action="/organizations/1/project-preparations"');
    expect(offer(true)).not.toContain('no guess');
    expect(offer(false)).toContain('no guess of its own');
});
