import { describe, expect, it } from 'vite-plus/test';

import ProposalList from '../pages/Improvements/Index';
import Proposal from '../pages/Improvements/Show';
import type { Blocked, Improvement } from '../types';
import { listedProject, onPage } from './onPage';
import { wayOut } from './proposals';

const shared = { auth: { user: null }, helper: null, guide: null };
const blocked: Blocked = {
    kind: 'test',
    says: 'A regression test would go to tests/**, which “Everywhere” protects.',
    rule_set: 5,
    tests_only: true,
};

it('leads to the rules that are in the way of a proposal', () => {
    const form = '/rule-sets/5/versions/create';
    expect(wayOut(blocked)).toEqual({ href: `${form}?turn_on=test_writer`, text: 'Let a test writer in' });
    // Nothing is turned on there, so it goes on from what somebody proposed before.
    expect(wayOut({ ...blocked, tests_only: false })).toEqual({
        href: `${form}?from=waiting`,
        text: 'Change the rules',
    });
    expect(wayOut({ ...blocked, rule_set: null }).href).toBe('/rule-sets');
});

describe('a proposal', () => {
    const improvement: Improvement = {
        id: 6,
        project_id: 4,
        kind: 'test',
        provider: 'sentry',
        external_id: '9',
        reference: 'SHOP-9',
        url: '',
        title: 'No price',
        task: 'Write a test.',
        hidden: [],
        digest: 'abc',
        state: 'proposed',
        agent_run_id: null,
        decided_by_id: null,
        decided_at: null,
        outcome: null,
        followed_up_at: null,
        came_back_at: null,
        resolve_minutes_before: null,
        resolve_minutes_after: null,
        created_at: '2026-12-01T10:00:00Z',
    };
    const paths = [{ level: 'org', paths: ['tests/**'] }];
    const page = (more: { blocked?: Blocked | null; canDismiss?: boolean; paths?: typeof paths }) => {
        const said = { paths, blocked: null, canDismiss: true, ...more };
        return onPage(
            <Proposal
                improvement={improvement}
                project={{ id: 4, name: 'Shop' }}
                agents={['claude-code']}
                canStart={said.canDismiss && said.blocked === null && said.paths.length > 0}
                decidedBy={null}
                mergedAt={null}
                followUpDays={14}
                {...said}
            />,
            shared,
        );
    };

    it('starts where someone could write it', () => {
        const html = page({});
        expect(html).toContain('Start a build run');
        expect(html).toContain('Dismiss');
        expect(html).toContain('Only paths every level allows');
    });

    it('says what is in the way instead, and leads whoever may change it there', () => {
        const html = page({ blocked });
        expect(html).toContain(`This proposal can’t start yet. ${blocked.says}`);
        expect(html).toMatch(
            /href="\/rule-sets\/5\/versions\/create\?turn_on=test_writer"[^>]*>.*Let a test writer in/,
        );
        expect(html).not.toContain('Start a build run');
        expect(html).toContain('Dismiss');
        const others = page({ blocked: { ...blocked, rule_set: null } });
        expect(others).toContain(blocked.says);
        expect(others).not.toMatch(/Let a test writer in|Look at the rules/);
    });

    it('can be dismissed where no rules ask for it any more', () => {
        const html = page({ paths: [] });
        expect(html).toContain('so this proposal can’t start.');
        expect(html).toContain('Dismiss');
        expect(html).not.toContain('Start a build run');
        const reader = page({ paths: [], canDismiss: false });
        expect(reader).not.toContain('Dismiss');
        expect(reader).toContain('Only people who start runs can start or dismiss a proposal.');
    });
});

it('leads from an empty list only whoever may say what a project hears from', () => {
    const projects = [listedProject(4, 'Shop')];
    const list = (mayChoose: boolean, id: number | null) =>
        onPage(<ProposalList improvements={[]} mayChoose={mayChoose} />, {
            ...shared,
            url: id ? `/improvements?project=${id}` : '/improvements',
            projects,
            choice: { id, missing: false, projects },
        });
    expect(list(true, 4)).toContain('href="/projects/4/edit#signals"');
    expect(list(true, null)).toContain('Choose a project');
    expect(list(false, 4)).not.toContain('/projects/4/edit');
    expect(list(false, null)).not.toContain('Choose a project');
});
