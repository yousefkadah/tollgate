import { expect, test } from 'vite-plus/test';

import { type Account, called, isCodeHost, together } from './accounts';

const dev: Account = { id: 1, host: 'github', account: 'dev' };
const acme: Account = { id: 2, host: 'github', account: 'acme' };
const unnamed: Account = { id: 3, host: 'gitlab', account: null };

test('names an account only where its service has several', () => {
    expect(called(dev, [dev, unnamed])).toBe('GitHub');
    expect(called(dev, [dev, acme])).toBe('GitHub · dev');
    expect(called(unnamed, [unnamed, { ...unnamed, id: 4, account: 'lab' }])).toBe('GitLab · account 3');
});

test('puts names in a sentence', () => {
    expect(together([])).toBe('');
    expect(together(['dev'])).toBe('dev');
    expect(together(['dev', 'acme'])).toBe('dev and acme');
    expect(together(['dev', 'acme', 'lab'])).toBe('dev, acme and lab');
});

test('knows which services hold code', () => {
    expect(isCodeHost('gitlab')).toBe(true);
    expect(isCodeHost('jira')).toBe(false);
});
