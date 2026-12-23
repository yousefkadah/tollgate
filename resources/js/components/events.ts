/** What a person or a shared channel can hear about. */
export type EventKey =
    | 'run.awaiting_approval'
    | 'run.waiting_for_person'
    | 'rule_version.awaiting_approval'
    | 'proposal.waiting'
    | 'run.failed'
    | 'run.blocked'
    | 'plan.limit_reached'
    | 'plan.limit_reset';

export const eventShort: Record<EventKey, string> = {
    'run.awaiting_approval': 'Change waits',
    'run.waiting_for_person': 'Your turn',
    'rule_version.awaiting_approval': 'Rules wait',
    'proposal.waiting': 'Proposal',
    'run.failed': 'Run failed',
    'run.blocked': 'Run blocked',
    'plan.limit_reached': 'Limit reached',
    'plan.limit_reset': 'Limit reset',
};
