import { expect, test } from 'vite-plus/test';

import type { RuleDocument } from '../../types';
import { askFor, protectedFrom } from './Editor';

const rules = (more: Partial<RuleDocument> = {}) => ({ protected: [], ...more }) as unknown as RuleDocument;

test('what a service saw leads to its own kinds of proposals, at the usual places', () => {
    expect(askFor(rules(), 'sentry', []).improvements).toEqual({ tests: ['tests/**'] });
    expect(askFor(rules(), 'pagerduty', []).improvements).toEqual({
        alerts: ['monitoring/**'],
        docs: ['docs/runbooks/**'],
    });
    expect(askFor(rules(), 'datadog', []).improvements).toEqual({ docs: ['docs/runbooks/**'] });
});

test('places that are there already stay', () => {
    const document = rules({ improvements: { tests: ['spec/**'], docs: [] } });
    expect(askFor(document, 'sentry', []).improvements).toEqual({ tests: ['spec/**'], docs: [] });
    expect(askFor(document, 'datadog', []).improvements).toEqual({ tests: ['spec/**'], docs: ['docs/runbooks/**'] });
});

test('a test is proposed where the rules say tests are', () => {
    const document = rules({ tests: { paths: ['spec/**', '**/*.spec.ts'] } });
    expect(askFor(document, 'sentry', []).improvements?.tests).toEqual(['spec/**', '**/*.spec.ts']);
});

test('tests nobody may change are opened for whoever writes only tests', () => {
    const document = rules({ protected: ['.env*', 'tests/**'] });
    const asked = askFor(document, 'sentry', ['tests/**']);
    expect(asked.protected).toEqual(['.env*']);
    expect(asked.tests?.paths).toEqual(['tests/**']);
    expect(asked.improvements?.tests).toEqual(['tests/**']);
    // A runbook needs no test.
    expect(askFor(document, 'datadog', ['tests/**']).protected).toEqual(['.env*', 'tests/**']);
});

test('where the rules name what agents may change, there is room for proposals too', () => {
    const document = rules({ writable: ['src/**', 'docs/**'] });
    // Only an agent that writes nothing else gets to the tests.
    const tests = askFor(document, 'sentry', []);
    expect(tests.writable).toEqual(['src/**', 'docs/**']);
    expect(tests.tests?.paths).toEqual(['tests/**']);
    const incidents = askFor(document, 'pagerduty', []);
    expect(incidents.writable).toEqual(['src/**', 'docs/**', 'monitoring/**']);
    expect(incidents.tests).toBeUndefined();
    // The places for tests are there already, and so is any file.
    const named = rules({ writable: ['src/**'], tests: { paths: ['spec/**'] } });
    expect(askFor(named, 'sentry', []).tests).toEqual({ paths: ['spec/**'] });
    expect(askFor(rules({ writable: ['**'] }), 'sentry', []).tests).toBeUndefined();
    expect(askFor(rules({ writable: null }), 'pagerduty', []).writable).toBeNull();
    expect(askFor(rules({ writable: ['tests/api/**'] }), 'sentry', []).tests?.paths).toEqual(['tests/**']);
});

test('what stays protected is said, and never opened', () => {
    const document = rules({ protected: ['.env*', 'docs/**', 'monitoring/prod/**'] });
    const asked = askFor(document, 'pagerduty', []);
    expect(asked.protected).toEqual(document.protected);
    // Part of a place leaves the rest of it.
    expect(protectedFrom(asked, 'pagerduty')).toEqual(['docs/**']);
    expect(protectedFrom(asked, 'sentry')).toEqual([]);
    expect(protectedFrom(rules({ protected: ['**'], improvements: { tests: ['tests/**'] } }), 'sentry')).toEqual([
        '**',
    ]);
});
