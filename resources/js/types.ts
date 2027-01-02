export interface User {
    id: number;
    name: string;
    email: string;
}

export interface SharedProps {
    name: string;
    status: string | null;
    /** What didn't work, in words for the person. */
    problem: string | null;
    auth: { user: User | null };
    /** The way to the first approved change, for whoever sets Tollgate up, until they are there. */
    guide: Guide | null;
    /** Set for whoever sets Tollgate up, who may ask an AI. `claude` is whether that can be their own Claude Code. */
    helper: { claude: boolean } | null;
    /** The project the pages are narrowed to, and those to choose from. `null` for a guest. */
    choice: ProjectChoice | null;
    [key: string]: unknown;
}

export interface ProjectChoice {
    /** The chosen project, or `null` for all of them. */
    id: number | null;
    /** Whether the address names a project that isn't there for this person. */
    missing: boolean;
    /** Every project of theirs, removed ones too, in the order they were added. */
    projects: ListedProject[];
}

export interface ListedProject {
    id: number;
    name: string;
    organization_id: number;
    organization: string;
    team: string | null;
    code_host: 'local' | PolicyCodeHost;
    removed: boolean;
    /** What waits in it for this person. */
    waiting: number;
    /** Whether more waits there than was looked at. */
    more: boolean;
    running: number;
}

/** One step of setting Tollgate up, with the page it is done on. */
export interface GuideStep {
    key: 'account' | 'ai' | 'code_host' | 'project' | 'run' | 'approval';
    title: string;
    note: string;
    state: 'done' | 'current' | 'waiting';
    optional: boolean;
    action: string;
    href: string | null;
}

export interface Guide {
    steps: GuideStep[];
    done: number;
    of: number;
}

export type RunMode = 'analyze' | 'assist' | 'build';

export type RunStatus =
    | 'queued'
    | 'running'
    | 'rejected'
    | 'failed'
    | 'completed'
    | 'awaiting_plan'
    | 'awaiting_approval'
    | 'approved'
    | 'delivered'
    | 'blocked'
    | 'declined'
    | 'stopped'
    | 'sent_back';

/** One agent's part of a task, as the plan has it. */
export interface PlannedPart {
    title: string;
    task: string;
    /** The only paths its agent may change. */
    paths: string[];
    /** Its place in the order. Parts with the same number work at the same time. */
    step: number;
    /** Whether it writes the tests. It goes first, and no other part may write any. */
    tests?: boolean;
}

export interface TeamPlan<P extends PlannedPart = PlannedPart> {
    summary: string;
    parts: P[];
}

/** `kept` stands for an earlier attempt's tests, as they were. */
export type PartState = 'later' | 'waiting' | 'working' | 'done' | 'kept' | 'failed' | 'stopped';

/** A part with how its agent is getting on, once it has one. */
export interface TeamPart extends PlannedPart {
    state: PartState;
    run: number | null;
    since: string | null;
    until: string | null;
    files: number | null;
    said: string | null;
    failure: string | null;
    spent_cents: number | null;
}

/** What became of the tests on their own, before there was any code for them. */
export interface TestsAlone {
    state: 'none' | 'trying' | 'asks' | 'nothing' | 'unclear' | 'untried';
    /** The checks that failed on them. */
    checks: string[];
    /** Why nobody tried them. */
    reason: string | null;
    /** The test writer's run. */
    run: number;
}

/** The agents that share a run's task. */
export interface Team {
    /** Whether an agent planned who does what. Without one, a test writer and a coder are two. */
    led: boolean;
    /** What the checks said of the tests alone, once their writer is done. */
    tests: TestsAlone | null;
    /** Whether whoever started the run asked to read the plan before the agents start. */
    see_first: boolean;
    plan: TeamPlan<TeamPart> | null;
    /** Why the lead's answer held no plan. */
    failure: string | null;
    /** Whether a person changed the lead's plan. */
    changed: boolean;
    started_at: string | null;
    started_by: string | null;
    /** How many steps' parts are in the change so far. */
    joined_steps: number;
    /** The most agents the rules let share a task. */
    most: number;
    can_start: boolean;
    spent_cents: number;
    plan_tokens: number;
}

/** Which part of which team's task a run is. */
export interface PartOf {
    run: number;
    task: string;
    title: string | null;
    paths: string[] | null;
    /** Whether it writes the tests. */
    tests: boolean;
    /** Whether the task has a test writer, so that no other part may touch a test. */
    tested: boolean;
    number: number;
    of: number | null;
}

/** How far a run got on one step. */
export type StepState = 'done' | 'current' | 'failed' | 'waiting';

/** One step of a run, as the journal recorded it. */
export interface RunStep {
    key: string;
    label: string;
    state: StepState;
    at: string | null;
}

export interface StoredCheck {
    name: string;
    command: string[];
    exit: string;
    duration_ms: number;
    stdout: string;
    stderr: string;
    truncated: boolean;
    passed: boolean;
    /** The end of what a failed check printed, cleaned of control characters. */
    printed?: string;
}

export interface StoredReport {
    seal: string;
    patch: string;
    tree: string;
    image: string;
    sandbox: string;
    isolated: boolean;
    checks: StoredCheck[];
    /** The services the checks ran beside, with their images. */
    services?: StoredService[];
}

export interface StoredService {
    name: string;
    image: string;
}

export interface StoredChange {
    path: string;
    kind: 'added' | 'modified' | 'deleted';
}

export type Provider =
    | 'github'
    | 'gitlab'
    | 'jira'
    | 'linear'
    | 'own_system'
    | 'azure_devops'
    | 'bitbucket'
    | 'sentry'
    | 'pagerduty'
    | 'datadog';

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
    risk?: Risk | null;
}

/** A change's risk score, every reason for it, and the approvals it needs. */
export interface Risk {
    model: string;
    score: number;
    tier: 'low' | 'medium' | 'high';
    factors: { name: string; points: number; reason: string; paths: string[] }[];
    requirements: Requirement[];
    /** What each reviewer the rules ask for said. */
    reviews?: Verdict[];
}

/** A reviewer's verdict, as Tollgate read it: what it found, or why it gave none. */
export interface Verdict {
    reviewer: string;
    findings: Finding[];
    failure: string | null;
    hash: string;
}

export interface Finding {
    severity: Severity;
    path: string | null;
    line: number | null;
    message: string;
}

export type Severity = 'low' | 'medium' | 'high' | 'critical';

export interface Requirement {
    level: string;
    reason: string;
    approvals: number;
    role: string | null;
    paths: string[];
    /** How many approvals count toward it so far, where that is known. */
    have?: number;
}

/** A requirement the change doesn't meet yet. */
export interface NeededApproval extends Requirement {
    /** Everyone whose approval would count toward it now. */
    people: { id: number; name: string }[];
}

export interface Delivery {
    provider: Provider;
    branch: string;
    commit: string;
    url: string;
    number: number | null;
    /** Whether it opened ready for review, not as a draft. */
    ready: boolean;
}

export interface OutsideCheck {
    name: string;
    state: 'running' | 'passed' | 'failed' | 'no_result';
    url: string | null;
    /** Whether the run's rules want it to pass. */
    needed: boolean;
}

/** The checks other services ran on a delivered change. */
export interface OutsideChecks {
    checks: OutsideCheck[];
    /** Checks the rules name that nothing reported yet. */
    missing: string[];
    standing: 'passed' | 'waiting' | 'failed' | null;
    /** How the change this one follows stood, if it follows one. */
    followed?: 'merged' | 'open' | 'stopped' | null;
    unread: string | null;
    read_at: string;
}

/** What became of a delivered request, once the code host merged or closed it. */
/** What a post-merge audit found on the branch the change merged into. */
export interface Audit {
    fate: 'kept' | 'reworked' | 'reverted';
    files: { path: string; fate: 'kept' | 'changed' | 'undone' }[];
    branch: string;
    tip: string;
    days_after_merge: number;
}

export interface Outcome {
    /** `updated`: a later attempt was delivered to the same request. */
    state: 'merged' | 'closed' | 'updated';
    at: string;
    /** The request's head when it ended; on a merge, anything but the delivered commit was added later. */
    head: string | null;
}

/** What a delivered change's pull or merge request was answered with. */
export interface RequestAnswers {
    failed: { name: string; url: string | null }[];
    comments: {
        id: string;
        by: string;
        place: string | null;
        url: string | null;
        /** What it says, unless the agent isn't told it. */
        text: string | null;
        held: string | null;
    }[];
    running: boolean;
    /** Why no attempt answers them, or not yet. */
    waiting: string | null;
    /** Why the checks couldn't be read. */
    unread: string | null;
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
    /** Paths that link to other repositories, which the sealed copy leaves out. */
    submodules: string[] | null;
    seal_hash: string | null;
    /** 1, or more once earlier attempts at the change were sent back or failed their checks. */
    attempt: number;
    previous_run_id: number | null;
    /** The notes an earlier attempt was sent back with. */
    notes: string | null;
    /** Why Tollgate started the run by itself, if no person did. */
    by_itself: ByItself | null;
    /** What the agent was told about the previous attempt's failed checks. */
    failed_checks: string | null;
    /** What the delivered change's request was answered with, once Tollgate read something. */
    answers: RequestAnswers | null;
    outside: OutsideChecks | null;
    /** The delivered run whose open request this change goes to, instead of a new one. */
    updates_run_id: number | null;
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
    /** The run whose report this one was started from. */
    report_run_id: number | null;
    /** The instruction file it shortens. */
    shortens: string | null;
    /** Whether several agents share the task. */
    team: boolean;
    /** The team's run, when this is one of its agents. */
    team_run_id: number | null;
    /** Whether it goes on from the change of the team before it. */
    carries_on: boolean;
    /** Whether another agent writes the tests before anyone writes the code. */
    tests_first: boolean;
    review: Review | null;
    delivery: Delivery | null;
    outcome: Outcome | null;
    audit: Audit | null;
    audited_at: string | null;
    improvement: ImprovementKind | null;
    route: string | null;
    routing: { route: string; estimate_cents: number; passed: string | null; own_plan?: boolean }[] | null;
    /** The most tokens it may use of its requester's own plan, when that pays for it. */
    plan_token_limit: number | null;
    /** What the run drew when its rules named a challenger. */
    challenger: ChallengerDraw | null;
    budget_month: string | null;
    settled_at: string | null;
    evidence: Evidence | null;
    created_at: string;
}

/** An agent the rules have read every change. */
export interface ChangeReader {
    does: 'review' | 'security' | 'guide';
    /** What a reviewer's findings are known by. */
    name: string | null;
    agent: string;
}

/** What a run's rules make of its loop, for its page to show. */
export interface LoopRules {
    /** The rules' own paths, then the ones Tollgate always protects. */
    protected: string[];
    /**
     * Where the run's agent may write, one list for each level that limits it. A path needs a place
     * in every list. Null when they leave it nowhere.
     */
    writable: string[][] | null;
    max_changed_files: number | null;
    checks: string[];
    reviewers: string[];
    /** Every agent that reads a change once its checks passed, in the order they do. */
    readers: ChangeReader[];
    requester_may_approve: boolean;
    /** How many attempts a change gets, the first included. */
    attempts: number;
    /** Whether a change whose required checks failed is tried again by itself. */
    retries_checks: boolean;
    /** How many agents may share a task. */
    team_size: number;
    /** Whether they leave a test writer somewhere to write. */
    test_writer: boolean;
}

/** The last attempt at a change before this one, from the same source. */
export interface AttemptBefore {
    number: number;
    hash: string;
    patch: string;
}

export interface GuidePlace {
    path: string;
    line: number | null;
}

export type GuideEffect = 'faster' | 'slower' | 'same' | 'unknown';

export interface GuideStep {
    text: string;
    changed: boolean;
    place: GuidePlace | null;
}

/** What an agent says a change does. */
export interface ChangeGuide {
    summary: string;
    before: GuideStep[];
    after: GuideStep[];
    speed: {
        effect: GuideEffect;
        summary: string;
        parts: { text: string; before: string; after: string; effect: GuideEffect; place: GuidePlace | null }[];
    };
    /** What it may mean for the projects that use this one. `null` if it doesn't say. */
    affects: { project: string; text: string }[] | null;
}

/** A change's guide on its run's page, or how to get one. */
export interface ShownGuide {
    by: string | null;
    at: string | null;
    guide: ChangeGuide | null;
    why_not: string | null;
    /** What the reader types to have their own Claude Code write one. */
    command: string | null;
}

/** A DSSE envelope holding the run's in-toto statement. */
export interface Evidence {
    payloadType: string;
    payload: string;
    signatures: { keyid: string; sig: string }[];
}

export interface GatewayRequest {
    id: number;
    method: string;
    path: string;
    model: string | null;
    status: number;
    input_tokens: number | null;
    output_tokens: number | null;
    cost_cents: number | null;
    refused: string | null;
    created_at: string;
}

export interface ModelRoute {
    id: number;
    organization_id: number;
    name: string;
    provider: 'anthropic' | 'openai' | 'google';
    model: string;
    base_url: string;
    input_price: number;
    output_price: number;
    max_data_class: string;
    credential: string;
    /** The most tokens one run may use of a person's own plan, on a route their plans pay for. */
    run_token_limit: number | null;
    /** `false` while a new one waits for a second person: nothing uses it. */
    in_force: boolean;
}

export interface Project {
    id: number;
    organization_id: number;
    name: string;
    code_host: 'local' | PolicyCodeHost;
    /** The account its code goes through there. */
    integration_id: number | null;
    repo: string;
    default_branch: string;
    image: string;
    /** The project's own agent command. Empty for one added from the console. */
    agent_command: string[];
    /** When someone removed it: nothing starts in it until it is brought back. */
    removed_at: string | null;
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
    /** The project a repository's rules are for. */
    project_id: number | null;
    name: string;
}

export interface RulePack {
    slug: string;
    name: string;
    summary: string;
    rules: Partial<RuleDocument>;
    /** The projects whose runs it would stop, in each organization this person could add it to. */
    stops: { organization: number; projects: { id: number; name: string }[] }[];
}

export interface CheckSpec {
    name: string;
    command: string[];
}

/** A service the checks need. `{password}` stands for a password made for each run. */
export interface ServiceSpec {
    name: string;
    image: string;
    port: number;
    command?: string[];
    env?: Record<string, string>;
    connect?: Record<string, string>;
}

export interface PathReview {
    paths: string[];
    approvals: number;
    role: string | null;
}

export interface HighRiskReview {
    score: number | null;
    approvals: number;
    role: string | null;
}

export interface ReviewerSpec {
    name: string;
    agent: string;
    image?: string | null;
    command?: string[];
    on?: string | null;
    approvals: number;
    role?: string | null;
}

/** The pull request an approved change opens. */
export interface RequestDocument {
    open_as?: 'ready' | 'draft';
    /** Checks other services run there that must pass. */
    checks?: string[];
}

export interface GuideSpec {
    agent: string;
    image?: string | null;
    command?: string[];
}

/** Who holds a change against its security lists, and what an open point costs. */
export interface SecuritySpec extends GuideSpec {
    approvals: number;
    role?: string | null;
}

export interface ReviewDocument {
    approvals: number | null;
    sensitive: string[];
    require: PathReview[];
    high_risk: HighRiskReview | null;
    reviewers?: ReviewerSpec[];
    /** Who writes each change's review guide. */
    guide?: GuideSpec;
    /** Who checks each change against the security lists it touches. */
    security?: SecuritySpec;
    /** Attempts a change gets, the first included. Three when no level says. */
    attempts?: number | null;
}

/** One rule version's document, as the server stores it. */
/** What a build run drew when its rules named a challenger; every attempt keeps the first's. */
export interface ChallengerDraw {
    level: string;
    agent: string | null;
    route: string | null;
    share: number;
    drawn: boolean;
    /** Why a change drawn for the challenger took its usual route instead. */
    refused: string | null;
    usual_agent: string;
}

/** Another agent, model route or both that a share of build runs goes to. */
/** Why Tollgate started a run by itself. */
export type ByItself = 'marked_ticket' | 'failed_checks' | 'answered_request';

/** What a level of the rules says about work Tollgate starts by itself. */
export interface AutomaticDocument {
    retry_checks?: boolean;
    start_marked?: boolean;
    follow_requests?: boolean;
    label?: string;
    at_once?: number;
}

export interface ChallengerDocument {
    agent?: string;
    route?: string;
    share: number;
}

export interface RuleDocument {
    writable: string[] | null;
    protected: string[];
    max_changed_files: number | null;
    checks: CheckSpec[];
    agents: string[];
    models: string[];
    data_class: string | null;
    sandboxes?: string[];
    budget_cents: number | null;
    requester_may_approve: boolean | null;
    review?: ReviewDocument | null;
    improvements?: ImprovementsDocument | null;
    services?: ServiceSpec[];
    /** Whether the agent gets its own copies of the services. Any level saying no wins. */
    agent_services?: boolean | null;
    /** Whether people may run Claude Code on their own computer, outside the sandbox. Any level saying no wins. */
    own_computer?: boolean | null;
    /** Whether agents leave lessons for the runs after them and are told those kept. Any level saying no wins. */
    lessons?: boolean | null;
    /** How many agents may share one task. One means there are no teams. The lowest level wins. */
    team_size?: number | null;
    /** Where tests are, which only a test writer may change, and whether every run gets one. */
    tests?: TestsDocument | null;
    challenger?: ChallengerDocument | null;
    automatic?: AutomaticDocument | null;
    request?: RequestDocument | null;
    /** The agent that studies how projects are built, in the sandbox. */
    study?: GuideSpec | null;
    [field: string]: unknown;
}

/** The values the rules editor offers, as the server lists them. */
export interface RuleOptions {
    agents: string[];
    sandboxes: string[];
    data_classes: string[];
    approving_roles: string[];
    severities: string[];
    models: string[];
    /** The organization's model routes, by name. */
    routes: string[];
    /** Checks other services ran on its latest pull requests. */
    outside_checks: string[];
}

export interface RuleVersion {
    id: number;
    rule_set_id: number;
    number: number;
    document: RuleDocument;
    fingerprint: string;
    status: RuleStatus;
    shadow: boolean;
    proposed_by_id: number;
    approved_by_id: number | null;
    /** Whether whoever proposed it approved it too, alone in the organization then. */
    self_approved: boolean;
    activated_at: string | null;
    /** The policy repository commit it was drafted at, when it came from one. */
    policy_commit: string | null;
    created_at: string;
}

export type RuleDraftStatus = 'open' | 'proposed' | 'superseded';

/** A rule version read from the policy repository. It changes nothing until it is proposed and approved. */
export interface RuleDraft {
    id: number;
    rule_set_id: number;
    source_commit: string;
    path: string;
    document: RuleDocument;
    fingerprint: string;
    status: RuleDraftStatus;
    rule_version_id: number | null;
    created_at: string;
}

export type PolicyCodeHost = 'github' | 'gitlab' | 'azure_devops' | 'bitbucket';

/** An organization's policy repository, as the last check left it. */
export interface PolicyRepository {
    id: number;
    organization_id: number;
    code_host: PolicyCodeHost;
    /** The account it is read with. */
    integration_id: number | null;
    repo: string;
    branch: string;
    directory: string;
    last_commit: string | null;
    problems: { path: string; reason: string }[];
    error: string | null;
    checked_at: string | null;
}

export interface Organization {
    id: number;
    name: string;
    slug: string;
    monthly_budget_cents: number | null;
}

export interface TestsDocument {
    paths?: string[];
    /** Whether every run that makes a change gets a test writer. Any level asking wins. */
    always?: boolean | null;
}

export type ImprovementKind = 'test' | 'alert' | 'doc';

/** A level's paths for each kind of proposal. A kind left out is never proposed. */
export interface ImprovementsDocument {
    tests?: string[];
    alerts?: string[];
    docs?: string[];
}

/** Why nobody could write a kind of proposal, although the rules ask for it. */
export interface Blocked {
    kind: ImprovementKind;
    /** What is in the way, in a sentence. */
    says: string;
    /** The rules someone would change, where this person may. */
    rule_set: number | null;
    /** Whether letting a test writer in there is enough. */
    tests_only: boolean;
}

export type ImprovementState = 'proposed' | 'started' | 'dismissed';

export interface Improvement {
    id: number;
    project_id: number;
    kind: ImprovementKind;
    provider: Provider;
    external_id: string;
    reference: string;
    url: string;
    title: string;
    task: string;
    hidden: string[];
    digest: string;
    state: ImprovementState;
    agent_run_id: number | null;
    decided_by_id: number | null;
    decided_at: string | null;
    outcome: ImprovementOutcome | null;
    followed_up_at: string | null;
    came_back_at: string | null;
    resolve_minutes_before: number | null;
    resolve_minutes_after: number | null;
    created_at: string;
}

/** Whether a proposal's signal came back after its change merged. */
export type ImprovementOutcome = 'came_back' | 'stayed_away';
