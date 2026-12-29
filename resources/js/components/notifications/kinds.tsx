import type { EventKey } from '../events';
import { Icon, type IconName } from '../icons';
import { Logo } from '../logos';

/** What a message can be sent to besides an inbox. */
export type Kind = 'slack' | 'teams' | 'webhook';

export interface EventInfo {
    key: EventKey;
    label: string;
    detail: string;
    /** About their own plan, so no shared channel hears it. */
    private: boolean;
}

export const eventIcon: Record<EventKey, IconName> = {
    'run.awaiting_approval': 'waiting',
    'run.waiting_for_person': 'terminal',
    'rule_version.awaiting_approval': 'rules',
    'proposal.waiting': 'proposals',
    'run.failed': 'warning',
    'run.blocked': 'blocked',
    'plan.limit_reached': 'gauge',
    'plan.limit_reset': 'waiting',
};

export const kinds: Record<Kind, { name: string; placeholder: string; help: string }> = {
    slack: {
        name: 'Slack',
        placeholder: 'https://hooks.slack.com/services/…',
        help: 'In Slack, add the Incoming Webhooks app and pick the channel, or “Privately to you”.',
    },
    teams: {
        name: 'Microsoft Teams',
        placeholder: 'https://….api.powerplatform.com/…',
        help: 'In Teams, open the menu of a channel, then Workflows, and take “Send webhook alerts to a channel”. Save it, and paste its address here.',
    },
    webhook: {
        name: 'Webhook',
        placeholder: 'https://example.com/tollgate',
        help: 'Tollgate sends each event as JSON, signed with the secret below.',
    },
};

export const inputClass = 'w-full rounded-md border border-rule bg-white px-3 py-2 text-sm';

export function ServiceMark({ kind, size = 'size-10' }: { kind: Kind | 'email'; size?: string }) {
    if (kind === 'slack' || kind === 'teams') {
        return <Logo service={kind} name={kinds[kind].name} size={size} />;
    }
    return (
        <span
            className={`flex shrink-0 items-center justify-center rounded-lg border border-rule bg-tint text-sign ${size}`}
        >
            <Icon name={kind === 'email' ? 'mail' : 'webhook'} className="size-5" />
        </span>
    );
}
