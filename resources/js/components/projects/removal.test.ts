import { expect, test } from 'vite-plus/test';

import { removal } from './removal';

test('takes every link off the branch', () => {
    expect(removal(['.worktrees/agent-one', 'vendor/lib'])).toBe('git rm --cached -- .worktrees/agent-one vendor/lib');
    expect(removal([])).toBeNull();
});

test('a path a repository made up never becomes a command', () => {
    for (const path of ['a; curl evil.example', '$(id)', 'a b', '`id`', "it's", 'a\nb', '-rf', '~/x', 'a&b', 'ü'])
        expect(removal(['vendor/lib', path])).toBeNull();
});
