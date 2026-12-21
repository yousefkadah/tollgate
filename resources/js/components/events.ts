/** What a person or a shared channel can hear about. */
export type EventKey =
    | 'run.awaiting_approval'
    | 'rule_version.awaiting_approval'
    | 'proposal.waiting'
    | 'run.failed'
    | 'run.blocked';

export const eventShort: Record<EventKey, string> = {
    'run.awaiting_approval': 'Change waits',
    'rule_version.awaiting_approval': 'Rules wait',
    'proposal.waiting': 'Proposal',
    'run.failed': 'Run failed',
    'run.blocked': 'Run blocked',
};
