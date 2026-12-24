import type { RuleDocument } from '../../types';

/** Claude Code run by whoever started the run, on their own computer. */
export const OWN_COMPUTER = 'claude-code-local';

export const agentLabels: Record<string, string> = {
    command: 'The project’s own command',
    'claude-code': 'Claude Code',
    [OWN_COMPUTER]: 'Claude Code, own computer',
    codex: 'Codex CLI',
    gemini: 'Gemini CLI',
    acp: 'ACP agent',
};

export const sandboxLabels: Record<string, string> = {
    docker: 'Docker',
    gvisor: 'gVisor',
    kata: 'Kata Containers',
    e2b: 'E2B',
};

export const roleLabels: Record<string, { one: string; many: string }> = {
    chief_engineer: { one: 'a chief engineer', many: 'chief engineers' },
    engineer: { one: 'an engineer', many: 'engineers' },
};

export const dataClassLabels: Record<string, { label: string; meaning: string }> = {
    public: { label: 'Public', meaning: 'Only open-source or public code.' },
    internal: { label: 'Internal', meaning: 'Up to internal company code.' },
    confidential: { label: 'Confidential', meaning: 'Up to code under customer or contract confidentiality.' },
    restricted: { label: 'Restricted', meaning: 'Any code, including code that must stay on approved models.' },
};

export const dollars = (cents: number) => `$${(cents / 100).toFixed(2)}`;

/** A check's command as a person would type it. */
export function commandText(argv: string[] | undefined): string {
    if (!argv || argv.length === 0) return '';
    if (argv.length === 3 && argv[0] === 'sh' && argv[1] === '-c') return argv[2];
    return argv.join(' ');
}

const plural = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

function approvals(count: number, role: string | null | undefined): string {
    const from = role ? roleLabels[role] : undefined;
    if (!from) return plural(count, 'approval');
    return count === 1 ? `1 approval from ${from.one}` : `${count} approvals from ${from.many}`;
}

/** One setting of a rule document, put in words. A list reads as its items. */
export interface Setting {
    key: string;
    label: string;
    value: string | string[];
    /** What an empty list means. */
    none?: string;
    /** Whether the level leaves this to others. */
    unset: boolean;
}

/** A switch for work Tollgate starts by itself, as the summary words it. */
const saying = (value: boolean | undefined) => (value == null ? 'Left to other levels' : value ? 'On' : 'Never');

/** A challenger as the summary words it. */
export function challengerText(challenger: RuleDocument['challenger']): string {
    if (challenger == null) return 'Left to other levels';
    if (challenger.share === 0) return 'None here';
    const agent = challenger.agent ? (agentLabels[challenger.agent] ?? challenger.agent) : null;
    const who =
        agent && challenger.route
            ? `${agent} on ${challenger.route}`
            : (agent ?? (challenger.route ? `The ${challenger.route} route` : 'Unnamed'));
    return `${who}, for ${challenger.share}% of build runs`;
}

export function settings(document: Partial<RuleDocument>): Setting[] {
    const review = document.review ?? null;
    const proposals = (key: 'tests' | 'alerts' | 'docs') => document.improvements?.[key] ?? [];
    const reviewers = review?.reviewers ?? [];

    return [
        {
            key: 'writable',
            label: 'Agents may change',
            value: document.writable == null ? 'Any file' : document.writable,
            none: 'Nothing',
            unset: document.writable == null,
        },
        {
            key: 'protected',
            label: 'Never changed',
            value: document.protected ?? [],
            none: 'Nothing protected here',
            unset: (document.protected ?? []).length === 0,
        },
        {
            key: 'tests.paths',
            label: 'Only a test writer may change',
            value: document.tests?.paths ?? [],
            none: 'The usual places for tests, in runs with a test writer',
            unset: (document.tests?.paths ?? []).length === 0,
        },
        {
            key: 'tests.always',
            label: 'Another agent writes the tests',
            value: document.tests?.always ? 'In every run' : 'When whoever starts the run asks',
            unset: !document.tests?.always,
        },
        {
            key: 'max_changed_files',
            label: 'Files per change',
            value:
                document.max_changed_files == null
                    ? 'No limit here'
                    : `Up to ${plural(document.max_changed_files, 'file')}`,
            unset: document.max_changed_files == null,
        },
        {
            key: 'checks',
            label: 'Checks that must pass',
            value: (document.checks ?? []).map((check) => `${check.name}: ${commandText(check.command)}`),
            none: 'None at this level',
            unset: (document.checks ?? []).length === 0,
        },
        {
            key: 'services',
            label: 'Services beside the checks',
            value: (document.services ?? []).map((service) => {
                const [repository, digest = ''] = service.image.split('@sha256:');
                return `${service.name} on port ${service.port}, from ${repository} (${digest.slice(0, 12)})`;
            }),
            none: 'None at this level',
            unset: (document.services ?? []).length === 0,
        },
        {
            key: 'agent_services',
            label: 'Agents get their own copies',
            value:
                document.agent_services == null
                    ? 'Left to other levels'
                    : document.agent_services
                      ? 'Allowed'
                      : 'Never',
            unset: document.agent_services == null,
        },
        {
            key: 'own_computer',
            label: 'Claude Code on people’s own computers',
            value: document.own_computer == null ? 'Left to other levels' : document.own_computer ? 'Allowed' : 'Never',
            unset: document.own_computer == null,
        },
        {
            key: 'lessons',
            label: 'Lessons from earlier runs',
            value: document.lessons == null ? 'Left to other levels' : document.lessons ? 'Passed on' : 'Off',
            unset: document.lessons == null,
        },
        {
            key: 'team_size',
            label: 'Agents on one task',
            value:
                document.team_size == null
                    ? 'Left to other levels'
                    : document.team_size === 1
                      ? 'One, no teams'
                      : `Up to ${document.team_size} as a team`,
            unset: document.team_size == null,
        },
        {
            key: 'agents',
            label: 'Agents',
            value: (document.agents ?? []).map((agent) => agentLabels[agent] ?? agent),
            none: 'Any agent',
            unset: (document.agents ?? []).length === 0,
        },
        {
            key: 'models',
            label: 'Models',
            value: document.models ?? [],
            none: 'Any model',
            unset: (document.models ?? []).length === 0,
        },
        {
            key: 'sandboxes',
            label: 'Sandboxes',
            value: (document.sandboxes ?? []).map((sandbox) => sandboxLabels[sandbox] ?? sandbox),
            none: 'Any sandbox',
            unset: (document.sandboxes ?? []).length === 0,
        },
        {
            key: 'data_class',
            label: 'Most sensitive code',
            value: document.data_class
                ? (dataClassLabels[document.data_class]?.label ?? document.data_class)
                : 'Not set here',
            unset: !document.data_class,
        },
        {
            key: 'challenger',
            label: 'Challenger',
            value: challengerText(document.challenger),
            unset: document.challenger == null,
        },
        {
            key: 'request.open_as',
            label: 'Pull requests open',
            value:
                document.request?.open_as === 'ready'
                    ? 'Ready for review'
                    : document.request?.open_as === 'draft'
                      ? 'As drafts'
                      : 'Other levels decide',
            unset: document.request?.open_as == null,
        },
        {
            key: 'request.checks',
            label: 'Checks there that must pass',
            value: document.request?.checks?.join(', ') || 'None named',
            unset: !document.request?.checks?.length,
        },
        {
            key: 'automatic.retry_checks',
            label: 'Retry failed checks by itself',
            value: saying(document.automatic?.retry_checks),
            unset: document.automatic?.retry_checks == null,
        },
        {
            key: 'automatic.follow_requests',
            label: 'Follow up on pull requests by itself',
            value: saying(document.automatic?.follow_requests),
            unset: document.automatic?.follow_requests == null,
        },
        {
            key: 'automatic.start_marked',
            label: 'Start marked tickets by itself',
            value:
                document.automatic?.start_marked === true
                    ? `Labelled “${document.automatic.label ?? 'tollgate'}”, ${document.automatic.at_once ?? 1} at a time`
                    : saying(document.automatic?.start_marked),
            unset: document.automatic?.start_marked == null,
        },
        {
            key: 'budget_cents',
            label: 'Spending per run',
            value: document.budget_cents == null ? 'No limit here' : `Up to ${dollars(document.budget_cents)}`,
            unset: document.budget_cents == null,
        },
        {
            key: 'requester_may_approve',
            label: 'Requester approves own change',
            value:
                document.requester_may_approve == null
                    ? 'Left to other levels'
                    : document.requester_may_approve
                      ? 'Allowed'
                      : 'Never',
            unset: document.requester_may_approve == null,
        },
        {
            key: 'review.approvals',
            label: 'Approvals per change',
            value: review?.approvals == null ? 'Not set here' : plural(review.approvals, 'person', 'people'),
            unset: review?.approvals == null,
        },
        {
            key: 'review.attempts',
            label: 'Attempts per change',
            value: review?.attempts == null ? 'Not set here' : plural(review.attempts, 'attempt', 'attempts'),
            unset: review?.attempts == null,
        },
        {
            key: 'review.sensitive',
            label: 'Sensitive paths',
            value: review?.sensitive ?? [],
            none: 'None',
            unset: (review?.sensitive ?? []).length === 0,
        },
        {
            key: 'review.require',
            label: 'Paths that need more',
            value: (review?.require ?? []).map(
                (rule) => `${rule.paths.join(', ')} need ${approvals(rule.approvals, rule.role)}`,
            ),
            none: 'None',
            unset: (review?.require ?? []).length === 0,
        },
        {
            key: 'review.high_risk',
            label: 'Risky changes',
            value: review?.high_risk
                ? `A risk score of ${review.high_risk.score ?? 50} or more needs ${approvals(review.high_risk.approvals, review.high_risk.role)}`
                : 'Nothing extra',
            unset: !review?.high_risk,
        },
        {
            key: 'review.reviewers',
            label: 'AI reviewers',
            value: reviewers.map(
                (reviewer) =>
                    `${reviewer.name} (${agentLabels[reviewer.agent] ?? reviewer.agent}): a ${reviewer.on ?? 'high'} finding or worse needs ${approvals(reviewer.approvals, reviewer.role)}`,
            ),
            none: 'None',
            unset: reviewers.length === 0,
        },
        {
            key: 'review.security',
            label: 'Security check',
            value: review?.security
                ? `${agentLabels[review.security.agent] ?? review.security.agent} holds each change against its security lists: an open point needs ${approvals(review.security.approvals, review.security.role)}`
                : 'No agent from these rules',
            unset: !review?.security,
        },
        {
            key: 'review.guide',
            label: 'Review guide',
            value: review?.guide
                ? `${agentLabels[review.guide.agent] ?? review.guide.agent} explains each change`
                : 'No agent from these rules',
            unset: !review?.guide,
        },
        {
            key: 'study',
            label: 'Structure studies',
            value: document.study
                ? `${agentLabels[document.study.agent] ?? document.study.agent} studies projects in the sandbox`
                : 'No agent from these rules',
            unset: !document.study,
        },
        ...(
            [
                ['tests', 'Test proposals may write'],
                ['alerts', 'Alert proposals may write'],
                ['docs', 'Runbook proposals may write'],
            ] as const
        ).map(([key, label]) => ({
            key: `improvements.${key}`,
            label,
            value: proposals(key).length > 0 ? proposals(key) : 'Off',
            unset: proposals(key).length === 0,
        })),
    ];
}

/** Every setting of a document, set ones first, as a compact list. */
export function RulesSummary({ document, compact = false }: { document: Partial<RuleDocument>; compact?: boolean }) {
    const all = settings(document);
    const shown = compact ? all.filter((setting) => !setting.unset) : all;
    return (
        <dl className="divide-y divide-rule/60 text-sm">
            {shown.map((setting) => (
                <div
                    key={setting.key}
                    className={`grid gap-1 py-2 ${compact ? '' : 'sm:grid-cols-[13rem_1fr] sm:gap-4'}`}
                >
                    <dt className={compact ? 'text-xs text-muted' : 'text-muted'}>{setting.label}</dt>
                    <dd className={setting.unset ? 'text-muted' : 'text-ink'}>
                        <Value setting={setting} />
                    </dd>
                </div>
            ))}
            {compact && shown.length === 0 && <p className="py-2 text-muted">This level adds no rules yet.</p>}
        </dl>
    );
}

function Value({ setting }: { setting: Setting }) {
    if (typeof setting.value === 'string') return <>{setting.value}</>;
    if (setting.value.length === 0) return <span className="text-muted">{setting.none}</span>;
    return (
        <ul className="flex flex-wrap gap-1">
            {setting.value.map((item) => (
                <li key={item} className="rounded bg-paper px-1.5 py-0.5 font-mono text-xs ring-1 ring-rule">
                    {item}
                </li>
            ))}
        </ul>
    );
}

/** How one setting differs between two documents. */
export interface Change {
    key: string;
    label: string;
    added: string[];
    removed: string[];
    from?: string;
    to?: string;
}

export function changes(before: Partial<RuleDocument> | null, after: Partial<RuleDocument>): Change[] {
    const old = new Map(settings(before ?? {}).map((setting) => [setting.key, setting]));
    const result: Change[] = [];
    for (const setting of settings(after)) {
        const previous = old.get(setting.key);
        const was = previous ? previous.value : [];
        if (JSON.stringify(was) === JSON.stringify(setting.value)) continue;
        if (Array.isArray(was) && Array.isArray(setting.value)) {
            const now = setting.value;
            result.push({
                key: setting.key,
                label: setting.label,
                added: now.filter((item) => !was.includes(item)),
                removed: was.filter((item) => !now.includes(item)),
            });
        } else {
            const words = (value: string | string[], none?: string) =>
                typeof value === 'string' ? value : value.length === 0 ? (none ?? 'None') : value.join(', ');
            result.push({
                key: setting.key,
                label: setting.label,
                added: [],
                removed: [],
                from: words(was, previous?.none),
                to: words(setting.value, setting.none),
            });
        }
    }
    return result;
}

/** What changes between two documents, setting by setting. */
export function ChangeList({ items, empty, stacked = false }: { items: Change[]; empty: string; stacked?: boolean }) {
    if (items.length === 0) return <p className="py-2 text-sm text-muted">{empty}</p>;
    return (
        <ul className="divide-y divide-rule/60 text-sm">
            {items.map((change) => (
                <li
                    key={change.key}
                    className={`grid gap-1.5 py-2.5 ${stacked ? '' : 'sm:grid-cols-[13rem_1fr] sm:gap-4'}`}
                >
                    <span className={stacked ? 'text-xs text-muted' : 'text-muted'}>{change.label}</span>
                    {change.from !== undefined ? (
                        <span className="flex flex-wrap items-center gap-2">
                            <span className="text-stop line-through decoration-stop/50">{change.from}</span>
                            <span aria-label="becomes" className="text-muted">
                                →
                            </span>
                            <span className="font-medium text-sign-deep">{change.to}</span>
                        </span>
                    ) : (
                        <span className="flex flex-wrap gap-1">
                            {change.removed.map((item) => (
                                <span
                                    key={`-${item}`}
                                    className="rounded bg-stop/10 px-1.5 py-0.5 font-mono text-xs text-stop line-through decoration-stop/50"
                                >
                                    <span className="sr-only">Removed </span>− {item}
                                </span>
                            ))}
                            {change.added.map((item) => (
                                <span
                                    key={`+${item}`}
                                    className="rounded bg-sign/10 px-1.5 py-0.5 font-mono text-xs text-sign-deep"
                                >
                                    <span className="sr-only">Added </span>+ {item}
                                </span>
                            ))}
                        </span>
                    )}
                </li>
            ))}
        </ul>
    );
}
