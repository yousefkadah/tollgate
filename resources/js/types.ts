export interface User {
    id: number;
    name: string;
    email: string;
}

export interface SharedProps {
    name: string;
    status: string | null;
    auth: { user: User | null };
    [key: string]: unknown;
}

export type RunMode = 'analyze' | 'assist' | 'build';

export type RunStatus =
    | 'queued'
    | 'running'
    | 'rejected'
    | 'failed'
    | 'completed'
    | 'awaiting_approval'
    | 'approved'
    | 'delivered'
    | 'blocked';

export interface StoredCheck {
    name: string;
    command: string[];
    exit: string;
    duration_ms: number;
    stdout: string;
    stderr: string;
    truncated: boolean;
    passed: boolean;
}

export interface StoredReport {
    seal: string;
    patch: string;
    tree: string;
    image: string;
    sandbox: string;
    isolated: boolean;
    checks: StoredCheck[];
}

export interface StoredChange {
    path: string;
    kind: 'added' | 'modified' | 'deleted';
}

export type Provider = 'github' | 'gitlab' | 'jira' | 'linear';

export interface TicketSource {
    provider: Provider;
    reference: string;
    url: string;
    title: string;
    author: string | null;
    hidden: string[];
    acceptance_criteria: string[];
    digest: string;
}

export interface Review {
    codeowners: string | null;
    owners: { path: string; owners: string[]; optional: boolean }[];
    problems: string[];
    branch_rules: {
        branch: string;
        readable: boolean;
        required_approvals: number | null;
        code_owner_review: boolean;
        required_checks: string[];
        note: string | null;
    } | null;
}

export interface Delivery {
    provider: Provider;
    branch: string;
    commit: string;
    url: string;
    number: number | null;
}

export interface AgentRun {
    id: number;
    project_id: number;
    requested_by_id: number;
    ticket: string;
    mode: RunMode;
    status: RunStatus;
    rule_version_ids: number[];
    agent: string;
    base_ref: string;
    base_commit: string | null;
    seal_hash: string | null;
    changes: StoredChange[] | null;
    violations: string[] | null;
    patch_hash: string | null;
    report: StoredReport | null;
    report_hash: string | null;
    rules_fingerprint: string | null;
    candidate_hash: string | null;
    findings: string | null;
    failure: string | null;
    budget_reserved_cents: number;
    budget_spent_cents: number;
    ticket_source: TicketSource | null;
    review: Review | null;
    delivery: Delivery | null;
    created_at: string;
}

export interface Project {
    id: number;
    organization_id: number;
    name: string;
    repo: string;
    default_branch: string;
    image: string;
}

export interface RunEvent {
    id: number;
    seq: number;
    kind: string;
    payload: string;
    hash: string;
    created_at: string | null;
}

export type RuleLevel = 'org' | 'team' | 'repo';
export type RuleStatus = 'pending' | 'active' | 'shadow' | 'retired';

export interface RuleSet {
    id: number;
    organization_id: number;
    level: RuleLevel;
    team: string | null;
    name: string;
}

export interface RuleVersion {
    id: number;
    rule_set_id: number;
    number: number;
    document: Record<string, unknown>;
    fingerprint: string;
    status: RuleStatus;
    shadow: boolean;
    proposed_by_id: number;
    approved_by_id: number | null;
    activated_at: string | null;
    created_at: string;
}
