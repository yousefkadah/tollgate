import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import Connected from './Connected';
import type { IntegrationRow, OnePress } from './services';

const card = (provider: string, settings: IntegrationRow['settings'], onePress: OnePress | null = 'back') => {
    const row: IntegrationRow = {
        id: 1,
        organization_id: 1,
        provider,
        account: null,
        settings,
        has_token: true,
        uses: { projects: [], rules: null },
    };
    return renderToStaticMarkup(
        <Connected row={row} onePress={onePress ?? undefined} addsProjects={false} beside={false} open={() => {}} />,
    );
};

const site = { url: 'https://acme.atlassian.net', signed_in: true };
const problem = 'Connect it with a token instead.';

test('a connection that stopped offers the token too, where one press goes straight to the service', () => {
    const stopped = card('jira', { ...site, problem });
    expect(stopped).toContain(problem);
    expect(stopped).toContain('Connect again');
    expect(stopped).toContain('Another way');
    // Here the press opens the panel, which has both ways.
    expect(card('jira', { url: 'https://jira.example.com', problem })).not.toContain('Another way');
    expect(card('pagerduty', { problem }, null)).not.toContain('Another way');
});

test('a connection that works is changed in one place', () => {
    const working = card('jira', site);
    expect(working).toContain('Change');
    expect(working).not.toContain('Another way');
});
