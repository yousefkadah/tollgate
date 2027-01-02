import { type Mark, marksOf } from '../projects/marks';
import type { Lane, Scene, Truck } from './scene';

/** One moment of the example: what the road shows, and what it means. */
export interface Moment {
    scene: Scene;
    says: string;
    /** What a person presses for it to go on. Without that it goes on by itself. */
    press?: string;
}

export const wish = 'Shops can put ads in the app of their customers. An ad is a picture, and a tap opens its link.';

const names = ['Shop system', 'Phone app', 'Servers'];
const marks = marksOf(names.map((name, index) => ({ id: index + 1, name, organization_id: 1 })));
export const markOf = (project: number): Mark | undefined => marks.get(project);

const lanes = (used: boolean[]): Lane[] =>
    names.map((name, index) => ({ project: index + 1, name, used: used[index] ?? true }));
const all = lanes([true, true, true]);
const two = lanes([true, true, false]);

const before = (given: Partial<Scene>): Scene => ({
    lanes: all,
    trucks: [],
    wish: 'wish',
    gate: 'shut',
    robot: null,
    ...given,
});
const driving = (...trucks: Omit<Truck, 'number' | 'lane'>[]): Scene => ({
    lanes: two,
    trucks: trucks.map((truck, index) => ({ number: index + 1, lane: index, ...truck })),
    wish: null,
    gate: 'open',
    robot: null,
});
const at = (stop: Truck['stop'], tone: Truck['tone'] = 'plain') => ({ stop, tone });

/** A made-up wish from its words to two merged changes, with a failed check on the way if it `fails`. */
export function story(fails: boolean): Moment[] {
    const waits = at('waits');
    return [
        { scene: before({}), says: 'A wish starts as your client said it.', press: 'Read the projects' },
        { scene: before({ robot: 'starts' }), says: 'An agent reads your projects. It can’t change anything.' },
        { scene: before({ robot: 0 }), says: 'Shop system: here a shop designs the app of its customers.' },
        {
            scene: before({ robot: 1 }),
            says: 'Phone app: it draws only the parts it knows. For ads it needs a new one.',
        },
        { scene: before({ robot: 2 }), says: 'Servers: nothing new is needed there.' },
        {
            scene: before({ lanes: two, wish: 'yes', gate: 'you' }),
            says: 'You get two tasks, and the questions only you can answer. Correct what is wrong, then say yes.',
            press: 'Yes, start the tasks',
        },
        {
            scene: driving(at('build'), waits),
            says: 'An agent builds task 1. Task 2 waits, because it needs what task 1 adds.',
        },
        { scene: driving(at('checks'), waits), says: 'Tollgate runs the project’s own checks on the change.' },
        ...(fails
            ? [
                  {
                      scene: driving(at('checks', 'bad'), waits),
                      says: 'A check failed, so the change stops here, and task 2 stays where it is.',
                      press: 'Try it again',
                  },
                  {
                      scene: driving(at('build'), waits),
                      says: 'The agent is told what failed, and builds it again.',
                  },
                  { scene: driving(at('checks'), waits), says: 'The checks run again, and now they pass.' },
              ]
            : []),
        {
            scene: driving(at('approve', 'you'), waits),
            says: 'The change is ready. It goes no further without you.',
            press: 'Approve this change',
        },
        { scene: driving(at('project'), at('build')), says: 'Task 1 is merged, so task 2 starts.' },
        { scene: driving(at('project'), at('checks')), says: 'The phone app has checks of its own.' },
        {
            scene: driving(at('project'), at('approve', 'you')),
            says: 'This change waits for your yes too.',
            press: 'Approve this change',
        },
        {
            scene: driving(at('project'), at('project')),
            says: 'Both projects have their part, in the right order.',
            press: 'Play it again',
        },
    ];
}

/** How long a moment stays that goes on by itself: long enough to read it while the trucks drive. */
export const lasts = ({ says }: Moment) => Math.max(2400, 1200 + says.length * 42);
