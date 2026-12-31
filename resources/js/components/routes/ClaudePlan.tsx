import { Link } from '@inertiajs/react';

import { Logo } from '../logos';

/** Whether Claude Code is on this computer, and whether the rules let it work here. */
export interface OwnClaude {
    here: boolean;
    allowed: boolean;
}

/** Tells whoever looks for their own Claude Code here that it needs nothing on this page. */
export function ClaudePlan({ here, allowed }: OwnClaude) {
    const [title, says, href, button] = !here
        ? [
              'Have a Claude plan?',
              'It needs nothing on this page. Install Claude Code on this computer and sign in to it, and your runs can use it with no API key.',
              '/accounts',
              'See how',
          ]
        : allowed
          ? [
                'Your own Claude Code is ready.',
                'It needs nothing on this page. Start a run and choose Claude Code on your computer: it uses your Claude plan, with no API key and no price per call.',
                '/runs/create',
                'Start a run',
            ]
          : [
                'Your own Claude Code is here, but your rules don’t let it work.',
                'It needs nothing on this page. Allow it once in your rules, under Agents and models, and your runs can use your Claude plan with no API key.',
                '/accounts',
                'Allow it',
            ];
    return (
        <div
            className={`mb-8 flex flex-wrap items-center gap-4 rounded-xl border bg-tint/60 p-4 text-sm ${here && !allowed ? 'border-amber' : 'border-good'}`}
        >
            <Logo service="claude" name="Claude Code" />
            <p className="min-w-0 flex-1 basis-64">
                <span className="font-medium">{title}</span> <span className="text-muted">{says}</span>
            </p>
            <Link
                href={href}
                className="flex min-h-10 items-center rounded-lg bg-sign px-4 font-medium text-white hover:bg-sign-deep"
            >
                {button}
            </Link>
        </div>
    );
}
