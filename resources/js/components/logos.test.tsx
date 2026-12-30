import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import { Logo, agentLogos } from './logos';

test('Claude Code has a sign of our own, beside its name', () => {
    const drawn = (service: string) => renderToStaticMarkup(<Logo service={service} name="Claude Code" />);
    for (const service of [agentLogos['claude-code'], agentLogos['claude-code-local'], 'anthropic']) {
        expect(drawn(service)).toContain('<svg');
        expect(drawn(service)).toContain('title="Claude Code"');
        // The colors of Claude's logo and of Anthropic's.
        expect(drawn(service)).not.toMatch(/#D97757|#191919/i);
    }
});
