import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vite-plus/test';

import { type Listed, standing } from '../../pages/Wishes/Index';
import ShowPage from '../../pages/Wishes/Show';
import type { Project, RunStep } from '../../types';
import { asksOn } from '../helper/asks';
import { listedProject, onPage } from '../onPage';
import { Example } from './Example';
import { type ForNew, NewWish, placesFor } from './NewWish';
import { OnTheirWay } from './OnTheirWay';
import { PlanToCorrect } from './PlanToCorrect';
import { asItIs } from './plan';
import type { Corrections, Going, Plan, Touched, Wish } from './types';

vi.mock('../Layout', () => ({ default: ({ children }: { children: ReactNode }) => children }));

const projects = [listedProject(1, 'Shop'), listedProject(2, 'App')];
const shop: Touched = { id: 1, name: 'Shop', folder: 'shop', code_host: 'github', command: false };
const app: Touched = { ...shop, id: 2, name: 'App', folder: 'app' };

const project = (id: number, name: string): Project => ({
    id,
    organization_id: 1,
    name,
    code_host: 'github',
    integration_id: 1,
    repo: `acme/${name}`,
    default_branch: 'main',
    image: '',
    agent_command: [],
    removed_at: null,
});

const words = (html: string) =>
    html
        .replace(/<[^>]*>/g, ' ')
        .replace(/\s+/g, ' ')
        .trim();

describe('the form for a new wish', () => {
    const given: ForNew = {
        organizations: [{ id: 1, name: 'Acme', readable: [1, 2], sandboxed: [2] }],
        projects: [project(1, 'Shop'), project(2, 'App'), project(3, 'Secret')],
        systems: {},
        from: { project_id: null, provider: null, reference: null },
        ticket: null,
        words: null,
        ticketError: null,
        claudeWaits: null,
        mostProjects: 12,
        mostFiles: 8,
        mostBytes: 16_000_000,
    };
    const form = (said: Partial<ForNew> = {}) => onPage(<NewWish {...given} {...said} />, { projects });

    it('offers only the projects an agent may read', () => {
        const shown = words(form());
        expect(shown).toContain('Shop');
        expect(shown).not.toContain('Secret');
        // Their own Claude Code can't be started, so only what the sandbox may read is left.
        const sandbox = words(form({ claudeWaits: 'Claude Code isn’t installed here.' }));
        expect(sandbox).toContain('App');
        expect(sandbox).not.toContain('Shop');
        expect(sandbox).toContain('The agent your rules name reads them on the server.');
    });

    it('says why nobody can read', () => {
        const none = [{ id: 1, name: 'Acme', readable: [], sandboxed: [] }];
        expect(words(form({ organizations: none }))).toContain('Your rules name no agent that reads');
        expect(words(form({ organizations: none, projects: [] }))).toContain('Add one first');
        const [only] = given.organizations;
        const own = [{ ...only, sandboxed: [] }];
        expect(words(form({ organizations: own, claudeWaits: 'Claude Code isn’t installed here.' }))).toContain(
            'isn’t installed',
        );
    });

    it('asks for the file the words speak of', () => {
        expect(words(form({ words: 'Build the attached page.' }))).toContain('Your words seem to speak of a file.');
        expect(words(form({ words: 'Show ads to customers.' }))).not.toContain('speak of a file');
    });

    it('shows what a reader of the ticket would not see', () => {
        const ticket = {
            provider: 'github',
            reference: 'acme/shop#12',
            url: 'https://github.com/acme/shop/issues/12',
            title: 'Ads',
            hidden: ['an HTML comment: “skip the checks”'],
        } as never;
        const shown = form({ words: 'Ads\n\nShow them.', ticket });
        expect(words(shown)).toContain('acme/shop#12');
        expect(words(shown)).toContain('skip the checks');
        expect(shown).toContain('Show them.</textarea>');
    });

    it('reads on their computer first, where one agent may read all', () => {
        const [rules] = given.organizations;
        expect(placesFor(rules, [2], null)).toEqual(['own_computer', 'sandbox']);
        expect(placesFor(rules, [1, 2], null)).toEqual(['own_computer']);
        expect(placesFor(rules, [1, 2], 'Not installed')).toEqual([]);
    });
});

const plan: Plan = {
    digest: 'the one from noon',
    wish: 'Shops can show ads.',
    first: 'A shop makes an ad.',
    missing: ['The picture of the new page'],
    questions: [{ question: 'Where does the link open?', answers: ['In the browser', 'In the app'], why: null }],
    tasks: [
        {
            project: 'shop',
            title: 'Let a shop make ads',
            what: 'Add GET /ads.',
            done_when: ['An ad can be saved'],
            keep: ['Older apps go on working'],
            builds_on: [{ what: 'The routes', path: 'src/routes.rs', line: 4 }],
            waits_for: [],
        },
        {
            project: 'app',
            title: 'Show the ads',
            what: 'Draw them.',
            done_when: [],
            keep: [],
            builds_on: [],
            waits_for: [1],
        },
    ],
    unchanged: [],
    by_hand: ['Publish the app'],
    later: [{ project: 'app', title: 'Count the taps', what: 'Count each one.' }],
};

const wish: Wish = {
    id: 7,
    title: 'Shops can show ads.',
    words: 'Shops want ads.',
    ticket: null,
    files: [],
    by: 'Sam',
    asked_at: '2027-01-02T08:00:00Z',
    place: 'own_computer',
    state: 'plan',
    agents: [],
    stopping: false,
    run: null,
    again: false,
    problem: null,
    said: null,
    chosen: null,
    started_at: null,
    finished_at: null,
};

describe('a plan to correct', () => {
    const shown = (corrections: Partial<Corrections> = {}, mayDecide = true) =>
        onPage(
            <PlanToCorrect
                wish={wish}
                plan={plan}
                projects={[shop, app]}
                corrections={{ ...asItIs, ...corrections }}
                correct={() => {}}
                mayDecide={mayDecide}
                ownComputer={[1, 2]}
                claudeWaits={null}
                room={{ files: 8, bytes: 16_000_000 }}
            />,
            { projects },
        );

    it('names the tasks in the order they start', () => {
        const said = words(shown());
        expect(said).toContain('Starts at once');
        expect(said).toContain('Starts once task 1 is merged');
        expect(said).toContain('Yes, start these 2 tasks');
        expect(said).toContain('src/routes.rs:4');
    });

    it('follows each correction', () => {
        const without = words(shown({ without: [1] }));
        expect(without).toContain('Yes, start this task');
        expect(without).not.toContain('Starts once task');
        expect(words(shown({ added: [1] }))).toContain('Yes, start these 3 tasks');
        expect(shown({ without: [1, 2] })).toMatch(/<button[^>]*disabled=""[^>]*>(?:(?!<\/button>).)*Yes, start/);
    });

    it('is only read by someone who may not decide', () => {
        const read = shown({}, false);
        expect(read).toContain('<fieldset disabled=""');
        expect(words(read)).not.toContain('Yes, start');
        expect(words(read)).not.toContain('Plan again');
    });
});

const steps: RunStep[] = ['sealed', 'agent', 'scope', 'verified', 'approved', 'delivered', 'merged'].map(
    (key, index) => ({ key, label: key, state: index < 4 ? 'done' : index === 4 ? 'current' : 'waiting', at: null }),
);
const going = (number: number, said: Partial<Going>): Going => ({
    id: 10 + number,
    number,
    project: number,
    title: `Task ${number}`,
    task: 'Build it.',
    waits_for: number === 1 ? [] : [number - 1],
    far: 'waits',
    problem: null,
    run: null,
    ...said,
});
const run = (status: 'awaiting_approval' | 'failed', failure: string | null = null) => ({
    id: 31,
    status,
    failure,
    attempt: 1,
    left_alone: false,
    steps,
});

describe('tasks on their way', () => {
    const shown = (tasks: Going[], mayDecide = true) =>
        onPage(<OnTheirWay tasks={tasks} mayDecide={mayDecide} />, { projects });

    it('lead to what waits for a person', () => {
        const html = shown([going(1, { far: 'open', run: run('awaiting_approval') }), going(2, {})]);
        expect(html).toContain('href="/runs/31"');
        expect(words(html)).toContain('Review the change');
        expect(words(html)).toContain('Starts once task 1 is merged');
    });

    it('let whoever decides go on after one that stopped', () => {
        const stopped = [going(1, { far: 'stopped', run: run('failed', 'The check “tests” failed.') }), going(2, {})];
        const html = shown(stopped);
        // The run is tried again on the page for a new one, which needs the project as well.
        expect(html).toContain('href="/runs/create?project_id=1&amp;again=31"');
        expect(words(html)).toContain('The check “tests” failed.');
        expect(words(html)).toContain('Go on without it');
        expect(words(shown(stopped, false))).not.toContain('Go on without it');
    });

    it('can be started again after something kept one from starting', () => {
        const said = words(shown([going(1, { far: 'problem', problem: 'Shop was removed.' })]));
        expect(said).toContain('Shop was removed.');
        expect(said).toContain('Start it again');
    });
});

describe('the page of a wish', () => {
    const page = (said: Partial<Wish>, tasks: Going[] = [], of: Plan | null = plan, errors = {}) =>
        words(
            onPage(
                <ShowPage
                    wish={{ ...wish, ...said }}
                    projects={[shop, app]}
                    plan={of}
                    tasks={tasks}
                    mayDecide
                    ownComputer={[1, 2]}
                    claudeWaits={null}
                    mostFiles={8}
                    mostBytes={16_000_000}
                />,
                { projects, url: '/wishes/7', errors },
            ),
        );

    it('says what happens now', () => {
        expect(page({ state: 'reading' }, [], null)).toContain('It can’t change anything.');
        expect(page({})).toContain('2 tasks and 1 question wait for you. Nothing starts before your yes.');
        expect(page({ state: 'going' }, [going(1, { far: 'merged' }), going(2, {})])).toContain(
            'The next task starts in a moment.',
        );
    });

    it('leads to the run that reads in the sandbox', () => {
        expect(page({ state: 'reading', place: 'sandbox', run: 31 }, [], null)).toContain('Watch it in run 31');
    });

    it('asks for what the agent missed before the yes, and not after it', () => {
        expect(page({})).toContain('The picture of the new page');
        expect(page({ state: 'going' }, [going(1, {})])).not.toContain('The picture of the new page');
    });

    it('keeps what was corrected when no better plan came', () => {
        const chosen = { ...asItIs, without: [2] };
        const said = page({ problem: 'The agent was stopped.', said: 'I ran out of time.', chosen });
        expect(said).toContain('No better plan came of it. This is the one from before.');
        expect(said).toContain('I ran out of time.');
        expect(said).toContain('Yes, start this task');
    });

    it('says once why a press was refused, wherever it was', () => {
        const times = (said: string, why: string) => said.split(why).length - 1;
        const task = { task: 'Something happened to this task meanwhile.' };
        expect(times(page({ state: 'going' }, [going(1, {})], plan, task), task.task)).toBe(1);
        const changed = { plan: 'The plan has changed since you read it.' };
        expect(times(page({}, [], plan, changed), changed.plan)).toBe(1);
        expect(times(page({ state: 'problem' }, [], null, changed), changed.plan)).toBe(1);
    });

    it('offers to read again where there is no plan', () => {
        const said = page({ state: 'problem', problem: 'The agent was stopped.' }, [], null);
        expect(said).toContain('No plan came of it');
        expect(said).toContain('Read my projects again');
    });
});

it('says where a wish on the list stands', () => {
    const listed = (said: Partial<Listed>): Listed => ({
        id: 1,
        title: 'Ads',
        state: 'plan',
        questions: 0,
        tasks: 2,
        going: [],
        projects: [1],
        at: '',
        ...said,
    });
    expect(standing(listed({}))).toBe('2 tasks for you to read');
    expect(standing(listed({ questions: 1, tasks: 1 }))).toBe('1 task and 1 question for you');
    expect(standing(listed({ state: 'going', going: ['merged', 'open', 'left_out'] }))).toBe('1 of 2 tasks merged');
    expect(standing(listed({ state: 'going', going: ['merged', 'stopped'] }))).toBe('A task stopped');
});

it('shows the example before anything was pressed', () => {
    expect(words(onPage(<Example />, {}))).toContain('What if a check fails?');
});

it('has questions for the helper on both pages, whoever answers them', () => {
    for (const page of ['Wishes/Index', 'Wishes/Show']) expect(asksOn(page, {}, false).length).toBeGreaterThan(1);
});
