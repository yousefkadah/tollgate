import { expect, test } from 'vite-plus/test';

import type { NeededApproval } from '../../types';
import { lastIsYours, missing, sharesPeople, tooFew } from './needed';

const ana = { id: 1, name: 'Ana' };
const ben = { id: 2, name: 'Ben' };

const need = (values: Partial<NeededApproval> = {}): NeededApproval => ({
    level: 'organization',
    reason: 'every change',
    approvals: 1,
    role: null,
    paths: [],
    have: 0,
    people: [ana],
    ...values,
});

test('knows whether your approval is the last one', () => {
    expect(lastIsYours([need()], 1)).toBe(true);
    // One approval counts for each line its person may fill.
    const chief = need({ role: 'chief_engineer', reason: 'changes to migrations/**' });
    expect(lastIsYours([need(), chief], 1)).toBe(true);
    expect(lastIsYours([need({ people: [ana, ben] }), chief], 2)).toBe(false);
    expect(lastIsYours([need({ approvals: 2 })], 1)).toBe(false);
    expect(lastIsYours([need({ approvals: 2, have: 1 })], 1)).toBe(true);
    expect(lastIsYours([], 1)).toBe(false);
    expect(lastIsYours([need()], undefined)).toBe(false);
    expect(missing(need({ approvals: 3, have: 1 }))).toBe(2);
    expect(sharesPeople([need(), chief])).toBe(true);
    expect(sharesPeople([need(), need({ people: [ben] })])).toBe(false);
});

test('says so when too few people are left to approve', () => {
    expect(tooFew(need())).toBeNull();
    expect(tooFew(need({ role: 'chief_engineer', people: [] }))).toMatch(
        /^Nobody can give it now\. Add a chief engineer who sees this project\./,
    );
    expect(tooFew(need({ approvals: 3 }))).toMatch(
        /^Only one person can give it now, and 3 are needed\. Add 2 people, each someone who approves changes and sees this project\./,
    );
});
