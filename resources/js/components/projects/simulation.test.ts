import { expect, test } from 'vite-plus/test';

import { type Simulated, choices, simulate } from './simulation';

const project: Simulated = {
    branch: 'develop',
    checks: [{ name: 'lint' }, { name: 'unit-tests' }, { name: 'no-keys' }],
    blind: ['no-keys'],
    protected: ['.github/**', 'tests/**'],
    sensitive: ['migrations/**'],
    wait_for: [],
    host: 'local',
    hostName: 'Your folder',
};
const ends = (what: Parameters<typeof simulate>[0], of = project) => simulate(what, of).at(-1)!;

test('only what its rules answer can be tried', () => {
    expect(choices(project).map(({ what }) => what)).toEqual(['works', 'breaks', 'protected', 'sensitive']);
    expect(choices({ ...project, protected: [], sensitive: [] }).map(({ what }) => what)).toEqual(['works', 'breaks']);
});

test('a good change goes all the way, past you', () => {
    expect(simulate('works', project).map(({ at }) => at)).toEqual(['agent', 'gate', 'checks', 'you', 'host']);
    const hosted = { ...project, host: 'github' as const, hostName: 'GitHub', wait_for: ['browser tests'] };
    expect(ends('works', hosted).text).toMatch(/into develop.*once browser tests passes/);
});

test('a protected file stops it at the gate, and broken code at the checks', () => {
    expect(ends('protected').at).toBe('gate');
    expect(ends('protected').text).toMatch(/^tests\/\*\* is protected/);
    expect(ends('breaks').at).toBe('checks');
    expect(ends('breaks').text).toMatch(/^lint and unit-tests can notice.*no-keys would have let it through/);
});

test('checks that notice nothing let broken code through to you', () => {
    const blind = { ...project, blind: ['lint', 'unit-tests', 'no-keys'] };
    expect(ends('breaks', blind).at).toBe('you');
    expect(ends('breaks', blind).tone).toBe('bad');
    expect(ends('breaks', blind).text).toMatch(/don’t notice broken code/);
});

test('a sensitive file reaches you, marked as riskier', () => {
    const you = simulate('sensitive', project).find(({ at }) => at === 'you')!;
    expect(you.text).toMatch(/migrations\/\*\*, which adds to its risk/);
});
