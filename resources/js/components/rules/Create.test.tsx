import { describe, expect, it, vi } from 'vite-plus/test';

import Create from '../../pages/RuleVersions/Create';
import type { RuleDocument } from '../../types';
import type { DraftFields } from '../helper/store';
import { onPage } from '../onPage';

/** What the helper wrote for the form, if anything. */
const helper = vi.hoisted(() => ({ wrote: null as { fields: DraftFields['rules'] } | null }));
vi.mock('../helper/store', async (original) => ({
    ...(await original<typeof import('../helper/store')>()),
    useDraft: () => helper.wrote,
}));

const rules = (more: Partial<RuleDocument> = {}): RuleDocument => ({
    writable: null,
    protected: ['.env*'],
    max_changed_files: null,
    checks: [],
    agents: [],
    models: [],
    data_class: null,
    budget_cents: null,
    requester_may_approve: null,
    ...more,
});
const options = {
    agents: [],
    sandboxes: [],
    data_classes: [],
    approving_roles: [],
    severities: [],
    models: [],
    routes: [],
    outside_checks: [],
};
const form = (
    query: string,
    {
        inForce = rules(),
        waiting = null,
        closedTests = [],
    }: { inForce?: RuleDocument; waiting?: RuleDocument | null; closedTests?: string[] } = {},
) =>
    onPage(
        <Create
            ruleSet={{ id: 9, organization_id: 1, project_id: null, level: 'org', name: 'Everywhere', team: null }}
            document={inForce}
            basedOn={1}
            waiting={waiting && { id: 7, number: 2, document: waiting }}
            options={options}
            alone
            closedTests={closedTests}
        />,
        { url: `/rule-sets/9/versions/create${query}`, auth: { user: null }, helper: null, guide: null },
    );
const text = (html: string) =>
    html
        .replace(/<[^>]*>/g, ' ')
        .replace(/\s+/g, ' ')
        .replace(/ ([.,])/g, '$1');
/** The rules the form would send. */
const sent = (html: string): RuleDocument =>
    JSON.parse(/name="document" value="([^"]*)"/.exec(html)![1].replaceAll('&quot;', '"'));
const closed = (html: string) => /<button type="submit"[^>]* disabled=""/.test(html);

const forSentry = rules({ improvements: { tests: ['tests/**'] } });

describe('the form for new rules', () => {
    it('starts from the version in force', () => {
        const html = form('');
        expect(text(html)).toContain('Starts from v1, the version in force.');
        expect(sent(html)).toEqual(rules());
        expect(closed(html)).toBe(true);
    });

    it('goes on from a version that waits, and shows everything that differs from the one in force', () => {
        const html = form('?turn_on=datadog', { waiting: forSentry });
        expect(text(html)).toContain('Starts from v2, which still waits for approval.');
        expect(html).toContain('href="/rule-sets/9/versions/create?turn_on=datadog&amp;from=in_force"');
        expect(sent(html).improvements).toEqual({ tests: ['tests/**'], docs: ['docs/runbooks/**'] });
        const changes = text(html).split('Changes from v1')[1];
        expect(changes).toContain('tests/**');
        expect(changes).toContain('docs/runbooks/**');
        expect(closed(html)).toBe(false);
    });

    it('says when the version that waits does it already', () => {
        const html = form('?turn_on=sentry', { waiting: forSentry });
        expect(text(html)).toContain('v2, which still waits for approval, does this already.');
        expect(html).toContain('href="/rule-versions/7"');
        expect(text(html)).not.toContain('This turns on proposals from Sentry.');
        // The same rules once more would only be one more version to read.
        expect(closed(html)).toBe(true);
        const inForce = form('?turn_on=sentry', { inForce: forSentry });
        expect(text(inForce)).toContain('v1, the version in force, does this already.');
        expect(closed(inForce)).toBe(true);
    });

    it('says what it opens for proposals, and what only a person can', () => {
        const named = form('?turn_on=pagerduty', { inForce: rules({ writable: ['src/**'], protected: ['docs/**'] }) });
        expect(text(named)).toContain(
            'Your rules name where agents may work. monitoring/** and docs/runbooks/** are there now too, for every agent.',
        );
        expect(text(named)).toContain('These rules protect docs/**, so nobody could write there yet.');
        const tests = form('?turn_on=sentry', { inForce: rules({ writable: ['src/**'] }) });
        expect(text(tests)).toContain('tests/** is a place for tests now. Only an agent that writes nothing else');
        const moved = form('?turn_on=sentry', {
            inForce: rules({ protected: ['tests/**'] }),
            closedTests: ['tests/**'],
        });
        expect(text(moved)).toContain('Your tests move from the protected files to the places for tests.');
        expect(text(moved)).not.toContain('is a place for tests now');
        for (const usual of [form('?turn_on=sentry'), moved]) {
            expect(text(usual)).not.toContain('Your rules name where agents may work');
            expect(text(usual)).not.toContain('nobody could write there yet');
        }
    });

    it('turns on what somebody just pressed, whatever the helper wrote before', () => {
        const written = rules({ agents: ['claude-code'] });
        helper.wrote = { fields: { rule_set: 9, name: 'Everywhere', based_on: 1, document: written } };
        const [opened, pressed] = [form(''), form('?turn_on=sentry')];
        helper.wrote = null;
        expect(sent(opened)).toEqual(written);
        expect(sent(pressed)).toEqual(forSentry);
    });

    it('knows nothing of a wish it has never heard of', () => {
        expect(sent(form('?turn_on=toString'))).toEqual(rules());
    });
});
