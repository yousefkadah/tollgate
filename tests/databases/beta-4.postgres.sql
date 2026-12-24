CREATE TABLE public.agent_runs (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    requested_by_id bigint NOT NULL,
    ticket text NOT NULL,
    mode character varying(16) NOT NULL,
    status character varying(32) NOT NULL,
    rule_version_ids json NOT NULL,
    agent character varying(255) NOT NULL,
    route character varying(255),
    base_ref character varying(255) NOT NULL,
    base_commit character varying(64),
    seal_hash character varying(64),
    changes json,
    violations json,
    patch bytea,
    patch_hash character varying(64),
    patch_tree character varying(64),
    report json,
    report_hash character varying(64),
    rules_fingerprint character varying(64),
    candidate_hash character varying(64),
    findings text,
    failure text,
    budget_reserved_cents bigint DEFAULT 0 NOT NULL,
    budget_spent_cents bigint DEFAULT 0 NOT NULL,
    workflow_run_id uuid,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    ticket_source json,
    review json,
    delivery json,
    routing json,
    budget_month character varying(7),
    gateway_token_hash character varying(64),
    settled_at timestamp(6) without time zone,
    evidence json,
    outcome json,
    audit json,
    audited_at timestamp(6) without time zone,
    improvement character varying(16),
    attempt integer DEFAULT 1 NOT NULL,
    previous_run_id bigint,
    notes text,
    challenger json,
    plan_token_limit bigint,
    by_itself character varying(255),
    failed_checks text,
    answers json,
    updates_run_id bigint,
    outside json,
    follows_run_id bigint,
    image character varying(255),
    submodules json,
    team boolean DEFAULT false NOT NULL,
    carries_on boolean DEFAULT false NOT NULL,
    team_part integer,
    team_run_id bigint,
    tests_first boolean DEFAULT false NOT NULL,
    lessons json
);
CREATE SEQUENCE public.agent_runs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.agent_runs_id_seq OWNED BY public.agent_runs.id;
CREATE TABLE public.api_tokens (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    name character varying(255) NOT NULL,
    token_hash character varying(64) NOT NULL,
    scopes json NOT NULL,
    last_used_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.api_tokens_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.api_tokens_id_seq OWNED BY public.api_tokens.id;
CREATE TABLE public.approvals (
    id bigint NOT NULL,
    agent_run_id bigint NOT NULL,
    approver_id bigint NOT NULL,
    candidate_hash character varying(64) NOT NULL,
    created_at timestamp(6) without time zone
);
CREATE SEQUENCE public.approvals_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.approvals_id_seq OWNED BY public.approvals.id;
CREATE TABLE public.budgets (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    month character varying(7) NOT NULL,
    limit_cents bigint,
    reserved_cents bigint DEFAULT 0 NOT NULL,
    spent_cents bigint DEFAULT 0 NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    CONSTRAINT budgets_amounts_check CHECK (((reserved_cents >= 0) AND (spent_cents >= 0)))
);
CREATE SEQUENCE public.budgets_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.budgets_id_seq OWNED BY public.budgets.id;
CREATE TABLE public.cache (
    key character varying(255) NOT NULL,
    value text NOT NULL,
    expiration timestamp(6) without time zone NOT NULL
);
CREATE TABLE public.cache_locks (
    key character varying(255) NOT NULL,
    owner character varying(255) NOT NULL,
    expiration timestamp(6) without time zone NOT NULL
);
CREATE TABLE public.chatgpt_accounts (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    client_id character varying(255) NOT NULL,
    subject character varying(255) NOT NULL,
    host_id character varying(64) NOT NULL,
    email character varying(255),
    access_token text,
    refresh_token text,
    expires_at timestamp(6) without time zone,
    connected_at timestamp(6) without time zone,
    weekly_token_limit bigint,
    notice text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.chatgpt_accounts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.chatgpt_accounts_id_seq OWNED BY public.chatgpt_accounts.id;
CREATE TABLE public.claude_accounts (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    week_limit_percent integer,
    week_used_percent integer,
    week_resets_at timestamp(6) without time zone,
    reported_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    five_hour_limit_percent integer,
    five_hour_used_percent integer,
    five_hour_resets_at timestamp(6) without time zone,
    told_until timestamp(6) without time zone
);
CREATE SEQUENCE public.claude_accounts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.claude_accounts_id_seq OWNED BY public.claude_accounts.id;
CREATE TABLE public.export_destinations (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    kind character varying(16) NOT NULL,
    name character varying(100) NOT NULL,
    endpoint character varying(2048) NOT NULL,
    settings json NOT NULL,
    credential text,
    secret text,
    run_event_cursor bigint DEFAULT 0 NOT NULL,
    organization_event_cursor bigint DEFAULT 0 NOT NULL,
    exported bigint DEFAULT 0 NOT NULL,
    failures bigint DEFAULT 0 NOT NULL,
    last_error text,
    last_attempt_at timestamp(6) without time zone,
    last_success_at timestamp(6) without time zone,
    next_attempt_at timestamp(6) without time zone,
    claimed_until timestamp(6) without time zone,
    created_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.export_destinations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.export_destinations_id_seq OWNED BY public.export_destinations.id;
CREATE TABLE public.failed_jobs (
    id bigint NOT NULL,
    job_id character varying(36) NOT NULL,
    connection character varying(255) NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    error text NOT NULL,
    failed_at timestamp(6) without time zone NOT NULL
);
CREATE SEQUENCE public.failed_jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.failed_jobs_id_seq OWNED BY public.failed_jobs.id;
CREATE TABLE public.gateway_requests (
    id bigint NOT NULL,
    agent_run_id bigint NOT NULL,
    method character varying(8) NOT NULL,
    path character varying(255) NOT NULL,
    model character varying(128),
    status integer NOT NULL,
    input_tokens bigint,
    output_tokens bigint,
    cost_cents bigint,
    refused character varying(255),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    reviewer_run_id bigint,
    plan_user_id bigint,
    plan_tokens bigint
);
CREATE SEQUENCE public.gateway_requests_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.gateway_requests_id_seq OWNED BY public.gateway_requests.id;
CREATE TABLE public.github_app_setups (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    app_id character varying(32) NOT NULL,
    slug character varying(100) NOT NULL,
    owner character varying(100) NOT NULL,
    private_key text NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.github_app_setups_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.github_app_setups_id_seq OWNED BY public.github_app_setups.id;
CREATE TABLE public.helper_calls (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    user_id bigint NOT NULL,
    talk character varying(36) NOT NULL,
    route character varying(255) NOT NULL,
    model character varying(255) NOT NULL,
    status integer NOT NULL,
    input_tokens bigint,
    output_tokens bigint,
    month character varying(7),
    held_cents bigint DEFAULT 0 NOT NULL,
    cost_cents bigint,
    plan_tokens bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.helper_calls_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.helper_calls_id_seq OWNED BY public.helper_calls.id;
CREATE TABLE public.helper_messages (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    user_id bigint NOT NULL,
    talk character varying(36) NOT NULL,
    from_person boolean NOT NULL,
    text text NOT NULL,
    suggestion json,
    draft json,
    refused text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    by_claude_code boolean DEFAULT false NOT NULL
);
CREATE SEQUENCE public.helper_messages_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.helper_messages_id_seq OWNED BY public.helper_messages.id;
CREATE TABLE public.improvements (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    kind character varying(16) NOT NULL,
    provider character varying(32) NOT NULL,
    external_id character varying(64) NOT NULL,
    reference character varying(64) NOT NULL,
    url character varying(2048) NOT NULL,
    title character varying(255) NOT NULL,
    task text NOT NULL,
    hidden json NOT NULL,
    digest character varying(64) NOT NULL,
    state character varying(16) NOT NULL,
    agent_run_id bigint,
    decided_by_id bigint,
    decided_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    outcome character varying(16),
    followed_up_at timestamp(6) without time zone,
    came_back_at timestamp(6) without time zone,
    resolve_minutes_before bigint,
    resolve_minutes_after bigint
);
CREATE SEQUENCE public.improvements_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.improvements_id_seq OWNED BY public.improvements.id;
CREATE TABLE public.integrations (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    provider character varying(32) NOT NULL,
    settings json NOT NULL,
    token text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.integrations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.integrations_id_seq OWNED BY public.integrations.id;
CREATE TABLE public.job_batch_jobs (
    batch_id character varying(36) NOT NULL,
    job_id character varying(36) NOT NULL,
    status character varying(16) NOT NULL
);
CREATE TABLE public.job_batches (
    id character varying(36) NOT NULL,
    name character varying(255),
    total_jobs integer NOT NULL,
    pending_jobs integer NOT NULL,
    failed_jobs integer NOT NULL,
    options text NOT NULL,
    created_at timestamp(6) without time zone NOT NULL,
    cancelled_at timestamp(6) without time zone,
    finished_at timestamp(6) without time zone
);
CREATE TABLE public.jobs (
    id bigint NOT NULL,
    queue character varying(255) NOT NULL,
    payload text NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    reserved_at timestamp(6) without time zone,
    available_at timestamp(6) without time zone NOT NULL,
    created_at timestamp(6) without time zone NOT NULL
);
CREATE SEQUENCE public.jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.jobs_id_seq OWNED BY public.jobs.id;
CREATE TABLE public.lesson_doubts (
    id bigint NOT NULL,
    lesson_id bigint NOT NULL,
    agent_run_id bigint NOT NULL,
    part_run_id bigint,
    why text NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.lesson_doubts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.lesson_doubts_id_seq OWNED BY public.lesson_doubts.id;
CREATE TABLE public.lessons (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    agent_run_id bigint,
    part_run_id bigint,
    text text NOT NULL,
    path text,
    state character varying(16) NOT NULL,
    edited boolean DEFAULT false NOT NULL,
    written_by_id bigint,
    decided_by_id bigint,
    decided_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.lessons_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.lessons_id_seq OWNED BY public.lessons.id;
CREATE TABLE public.marked_tickets (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    provider character varying(255) NOT NULL,
    reference character varying(255) NOT NULL,
    url text NOT NULL,
    title text NOT NULL,
    state character varying(255) NOT NULL,
    reason text,
    agent_run_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.marked_tickets_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.marked_tickets_id_seq OWNED BY public.marked_tickets.id;
CREATE TABLE public.memberships (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    user_id bigint NOT NULL,
    role character varying(32) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.memberships_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.memberships_id_seq OWNED BY public.memberships.id;
CREATE TABLE public.migrations (
    id integer NOT NULL,
    migration character varying(255) NOT NULL,
    batch integer NOT NULL
);
CREATE SEQUENCE public.migrations_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.migrations_id_seq OWNED BY public.migrations.id;
CREATE TABLE public.model_routes (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    name character varying(64) NOT NULL,
    provider character varying(32) NOT NULL,
    model character varying(128) NOT NULL,
    base_url character varying(2048) NOT NULL,
    input_price bigint NOT NULL,
    output_price bigint NOT NULL,
    max_data_class character varying(16) NOT NULL,
    credential character varying(128) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    run_token_limit bigint,
    CONSTRAINT model_routes_prices_check CHECK (((input_price >= 0) AND (output_price >= 0)))
);
CREATE SEQUENCE public.model_routes_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.model_routes_id_seq OWNED BY public.model_routes.id;
CREATE TABLE public.notification_channels (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    kind character varying(16) NOT NULL,
    name character varying(100) NOT NULL,
    team character varying(100),
    url text NOT NULL,
    secret text,
    hint character varying(255) NOT NULL,
    events json NOT NULL,
    created_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.notification_channels_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.notification_channels_id_seq OWNED BY public.notification_channels.id;
CREATE TABLE public.notification_settings (
    id bigint NOT NULL,
    user_id bigint NOT NULL,
    choices json NOT NULL,
    slack_webhook text,
    teams_webhook text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.notification_settings_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.notification_settings_id_seq OWNED BY public.notification_settings.id;
CREATE TABLE public.organization_events (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    seq bigint NOT NULL,
    kind character varying(255) NOT NULL,
    payload text NOT NULL,
    prev_hash character varying(64) NOT NULL,
    hash character varying(64) NOT NULL,
    created_at timestamp(6) without time zone
);
CREATE SEQUENCE public.organization_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.organization_events_id_seq OWNED BY public.organization_events.id;
CREATE TABLE public.organizations (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    slug character varying(255) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    monthly_budget_cents bigint,
    retention_days bigint
);
CREATE SEQUENCE public.organizations_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.organizations_id_seq OWNED BY public.organizations.id;
CREATE TABLE public.policy_repositories (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    code_host character varying(16) NOT NULL,
    repo character varying(255) NOT NULL,
    branch character varying(255) NOT NULL,
    directory character varying(255) NOT NULL,
    last_commit character varying(64),
    files json NOT NULL,
    problems json NOT NULL,
    error text,
    checked_at timestamp(6) without time zone,
    linked_by_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    integration_id bigint,
    waits_on character varying(255)
);
CREATE SEQUENCE public.policy_repositories_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.policy_repositories_id_seq OWNED BY public.policy_repositories.id;
CREATE TABLE public.project_suggestions (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    "position" integer NOT NULL,
    folder text NOT NULL,
    name character varying(255) NOT NULL,
    about text NOT NULL,
    why_here text,
    branch character varying(255) NOT NULL,
    code_host character varying(255),
    host_repo character varying(255),
    dockerfile text,
    image character varying(255),
    document json NOT NULL,
    watch_out json NOT NULL,
    uses json NOT NULL,
    trial json,
    doing character varying(255),
    project_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.project_suggestions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.project_suggestions_id_seq OWNED BY public.project_suggestions.id;
CREATE TABLE public.project_uses (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    used_project_id bigint NOT NULL,
    how character varying(255),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.project_uses_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.project_uses_id_seq OWNED BY public.project_uses.id;
CREATE TABLE public.projects (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    name character varying(255) NOT NULL,
    team character varying(255),
    code_host character varying(32) NOT NULL,
    repo character varying(255) NOT NULL,
    default_branch character varying(255) NOT NULL,
    data_class character varying(32) NOT NULL,
    image character varying(255) NOT NULL,
    agent_command json NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    sentry_project character varying(100),
    pagerduty_service character varying(32),
    datadog_monitor_tag character varying(200),
    removed_at timestamp(6) without time zone,
    integration_id bigint,
    waits_on character varying(255)
);
CREATE SEQUENCE public.projects_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.projects_id_seq OWNED BY public.projects.id;
CREATE TABLE public.reviewer_runs (
    id bigint NOT NULL,
    agent_run_id bigint NOT NULL,
    name character varying(32) NOT NULL,
    agent character varying(32) NOT NULL,
    tree character varying(64) NOT NULL,
    route character varying(255),
    budget_month character varying(7),
    budget_reserved_cents bigint DEFAULT 0 NOT NULL,
    budget_spent_cents bigint DEFAULT 0 NOT NULL,
    gateway_token_hash character varying(64),
    settled_at timestamp(6) without time zone,
    sandbox character varying(32),
    exit character varying(32),
    duration_ms bigint,
    answer text,
    failure text,
    finished_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    plan_token_limit bigint
);
CREATE SEQUENCE public.reviewer_runs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.reviewer_runs_id_seq OWNED BY public.reviewer_runs.id;
CREATE TABLE public.rule_drafts (
    id bigint NOT NULL,
    rule_set_id bigint NOT NULL,
    source_commit character varying(64) NOT NULL,
    path character varying(255) NOT NULL,
    document json NOT NULL,
    fingerprint character varying(64) NOT NULL,
    status character varying(16) NOT NULL,
    rule_version_id bigint,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.rule_drafts_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.rule_drafts_id_seq OWNED BY public.rule_drafts.id;
CREATE TABLE public.rule_sets (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    level character varying(16) NOT NULL,
    team character varying(255),
    project_id bigint,
    name character varying(255) NOT NULL,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.rule_sets_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.rule_sets_id_seq OWNED BY public.rule_sets.id;
CREATE TABLE public.rule_versions (
    id bigint NOT NULL,
    rule_set_id bigint NOT NULL,
    number integer NOT NULL,
    document json NOT NULL,
    fingerprint character varying(64) NOT NULL,
    status character varying(16) NOT NULL,
    shadow boolean DEFAULT false NOT NULL,
    proposed_by_id bigint NOT NULL,
    approved_by_id bigint,
    activated_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    policy_commit character varying(64),
    self_approved boolean DEFAULT false NOT NULL,
    CONSTRAINT rule_versions_approver_check CHECK ((((approved_by_id IS NULL) AND (self_approved = false)) OR ((approved_by_id <> proposed_by_id) AND (self_approved = false)) OR ((approved_by_id = proposed_by_id) AND (self_approved = true))))
);
CREATE SEQUENCE public.rule_versions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.rule_versions_id_seq OWNED BY public.rule_versions.id;
CREATE TABLE public.run_events (
    id bigint NOT NULL,
    agent_run_id bigint NOT NULL,
    seq bigint NOT NULL,
    kind character varying(255) NOT NULL,
    payload text NOT NULL,
    prev_hash character varying(64) NOT NULL,
    hash character varying(64) NOT NULL,
    created_at timestamp(6) without time zone
);
CREATE SEQUENCE public.run_events_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.run_events_id_seq OWNED BY public.run_events.id;
CREATE TABLE public.sessions (
    id character varying(255) NOT NULL,
    user_id bigint,
    ip_address character varying(45),
    user_agent text,
    payload text NOT NULL,
    last_activity timestamp(6) without time zone NOT NULL
);
CREATE TABLE public.studies (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    requested_by_id bigint NOT NULL,
    projects json NOT NULL,
    answer text,
    failure text,
    finished_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    agent_run_id bigint
);
CREATE SEQUENCE public.studies_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.studies_id_seq OWNED BY public.studies.id;
CREATE TABLE public.suggestions (
    id bigint NOT NULL,
    study_id bigint NOT NULL,
    project_id bigint NOT NULL,
    title character varying(255) NOT NULL,
    why text NOT NULL,
    change text NOT NULL,
    size character varying(255) NOT NULL,
    places json NOT NULL,
    state character varying(255) NOT NULL,
    reason character varying(255),
    agent_run_id bigint,
    decided_by_id bigint,
    decided_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.suggestions_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.suggestions_id_seq OWNED BY public.suggestions.id;
CREATE TABLE public.team_plans (
    id bigint NOT NULL,
    agent_run_id bigint NOT NULL,
    see_first boolean DEFAULT true NOT NULL,
    answer text,
    plan json,
    failure text,
    changed boolean DEFAULT false NOT NULL,
    started_by_id bigint,
    started_at timestamp(6) without time zone,
    joined_steps integer DEFAULT 0 NOT NULL,
    tree_hash character varying(64),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    tests_run_id bigint
);
CREATE SEQUENCE public.team_plans_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.team_plans_id_seq OWNED BY public.team_plans.id;
CREATE TABLE public.ticket_watches (
    id bigint NOT NULL,
    project_id bigint NOT NULL,
    started_by_id bigint NOT NULL,
    provider character varying(255) NOT NULL,
    place character varying(255) NOT NULL,
    agent character varying(255) NOT NULL,
    checked_at timestamp(6) without time zone,
    problem text,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.ticket_watches_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.ticket_watches_id_seq OWNED BY public.ticket_watches.id;
CREATE TABLE public.users (
    id bigint NOT NULL,
    name character varying(255) NOT NULL,
    email character varying(255) NOT NULL,
    email_verified_at timestamp(6) without time zone,
    password character varying(255),
    remember_token character varying(100),
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone,
    provider character varying(255),
    provider_id character varying(255)
);
CREATE SEQUENCE public.users_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.users_id_seq OWNED BY public.users.id;
CREATE TABLE public.worker_jobs (
    id bigint NOT NULL,
    agent_run_id bigint NOT NULL,
    organization_id bigint NOT NULL,
    kind character varying(16) NOT NULL,
    status character varying(16) NOT NULL,
    worker_id bigint,
    sandbox character varying(32),
    claimed_at timestamp(6) without time zone,
    finished_at timestamp(6) without time zone,
    result json,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.worker_jobs_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.worker_jobs_id_seq OWNED BY public.worker_jobs.id;
CREATE TABLE public.workers (
    id bigint NOT NULL,
    organization_id bigint NOT NULL,
    name character varying(64) NOT NULL,
    location character varying(16) NOT NULL,
    max_data_class character varying(16) NOT NULL,
    token_hash character varying(64) NOT NULL,
    sandbox character varying(32),
    last_seen_at timestamp(6) without time zone,
    created_at timestamp(6) without time zone,
    updated_at timestamp(6) without time zone
);
CREATE SEQUENCE public.workers_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.workers_id_seq OWNED BY public.workers.id;
CREATE TABLE public.workflow_attributes (
    run_id character varying(36) NOT NULL,
    name character varying(255) NOT NULL,
    value character varying(255) NOT NULL
);
CREATE TABLE public.workflow_resumes (
    run_id character varying(36) NOT NULL,
    token character varying(255) NOT NULL,
    number bigint NOT NULL,
    value text NOT NULL,
    created_at timestamp(6) without time zone NOT NULL
);
CREATE TABLE public.workflow_runs (
    id character varying(36) NOT NULL,
    workflow character varying(255) NOT NULL,
    input text NOT NULL,
    context text NOT NULL,
    connection character varying(255) NOT NULL,
    queue character varying(255) NOT NULL,
    status character varying(16) NOT NULL,
    output text,
    error text,
    wake_at timestamp(6) without time zone,
    leased_until timestamp(6) without time zone,
    lease_token character varying(36),
    created_at timestamp(6) without time zone NOT NULL,
    finished_at timestamp(6) without time zone,
    unique_key character varying(255),
    purge_data boolean DEFAULT false NOT NULL
);
CREATE TABLE public.workflow_steps (
    id bigint NOT NULL,
    run_id character varying(36) NOT NULL,
    kind character varying(8) NOT NULL,
    name character varying(255) NOT NULL,
    status character varying(16) NOT NULL,
    tries integer NOT NULL,
    output text,
    error text,
    wake_at timestamp(6) without time zone,
    started_at timestamp(6) without time zone NOT NULL,
    finished_at timestamp(6) without time zone
);
CREATE SEQUENCE public.workflow_steps_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;
ALTER SEQUENCE public.workflow_steps_id_seq OWNED BY public.workflow_steps.id;
CREATE TABLE public.workflow_waits (
    token character varying(255) NOT NULL,
    run_id character varying(36) NOT NULL,
    number integer,
    resumed_at timestamp(6) without time zone
);
ALTER TABLE ONLY public.agent_runs ALTER COLUMN id SET DEFAULT nextval('public.agent_runs_id_seq'::regclass);
ALTER TABLE ONLY public.api_tokens ALTER COLUMN id SET DEFAULT nextval('public.api_tokens_id_seq'::regclass);
ALTER TABLE ONLY public.approvals ALTER COLUMN id SET DEFAULT nextval('public.approvals_id_seq'::regclass);
ALTER TABLE ONLY public.budgets ALTER COLUMN id SET DEFAULT nextval('public.budgets_id_seq'::regclass);
ALTER TABLE ONLY public.chatgpt_accounts ALTER COLUMN id SET DEFAULT nextval('public.chatgpt_accounts_id_seq'::regclass);
ALTER TABLE ONLY public.claude_accounts ALTER COLUMN id SET DEFAULT nextval('public.claude_accounts_id_seq'::regclass);
ALTER TABLE ONLY public.export_destinations ALTER COLUMN id SET DEFAULT nextval('public.export_destinations_id_seq'::regclass);
ALTER TABLE ONLY public.failed_jobs ALTER COLUMN id SET DEFAULT nextval('public.failed_jobs_id_seq'::regclass);
ALTER TABLE ONLY public.gateway_requests ALTER COLUMN id SET DEFAULT nextval('public.gateway_requests_id_seq'::regclass);
ALTER TABLE ONLY public.github_app_setups ALTER COLUMN id SET DEFAULT nextval('public.github_app_setups_id_seq'::regclass);
ALTER TABLE ONLY public.helper_calls ALTER COLUMN id SET DEFAULT nextval('public.helper_calls_id_seq'::regclass);
ALTER TABLE ONLY public.helper_messages ALTER COLUMN id SET DEFAULT nextval('public.helper_messages_id_seq'::regclass);
ALTER TABLE ONLY public.improvements ALTER COLUMN id SET DEFAULT nextval('public.improvements_id_seq'::regclass);
ALTER TABLE ONLY public.integrations ALTER COLUMN id SET DEFAULT nextval('public.integrations_id_seq'::regclass);
ALTER TABLE ONLY public.jobs ALTER COLUMN id SET DEFAULT nextval('public.jobs_id_seq'::regclass);
ALTER TABLE ONLY public.lesson_doubts ALTER COLUMN id SET DEFAULT nextval('public.lesson_doubts_id_seq'::regclass);
ALTER TABLE ONLY public.lessons ALTER COLUMN id SET DEFAULT nextval('public.lessons_id_seq'::regclass);
ALTER TABLE ONLY public.marked_tickets ALTER COLUMN id SET DEFAULT nextval('public.marked_tickets_id_seq'::regclass);
ALTER TABLE ONLY public.memberships ALTER COLUMN id SET DEFAULT nextval('public.memberships_id_seq'::regclass);
ALTER TABLE ONLY public.migrations ALTER COLUMN id SET DEFAULT nextval('public.migrations_id_seq'::regclass);
ALTER TABLE ONLY public.model_routes ALTER COLUMN id SET DEFAULT nextval('public.model_routes_id_seq'::regclass);
ALTER TABLE ONLY public.notification_channels ALTER COLUMN id SET DEFAULT nextval('public.notification_channels_id_seq'::regclass);
ALTER TABLE ONLY public.notification_settings ALTER COLUMN id SET DEFAULT nextval('public.notification_settings_id_seq'::regclass);
ALTER TABLE ONLY public.organization_events ALTER COLUMN id SET DEFAULT nextval('public.organization_events_id_seq'::regclass);
ALTER TABLE ONLY public.organizations ALTER COLUMN id SET DEFAULT nextval('public.organizations_id_seq'::regclass);
ALTER TABLE ONLY public.policy_repositories ALTER COLUMN id SET DEFAULT nextval('public.policy_repositories_id_seq'::regclass);
ALTER TABLE ONLY public.project_suggestions ALTER COLUMN id SET DEFAULT nextval('public.project_suggestions_id_seq'::regclass);
ALTER TABLE ONLY public.project_uses ALTER COLUMN id SET DEFAULT nextval('public.project_uses_id_seq'::regclass);
ALTER TABLE ONLY public.projects ALTER COLUMN id SET DEFAULT nextval('public.projects_id_seq'::regclass);
ALTER TABLE ONLY public.reviewer_runs ALTER COLUMN id SET DEFAULT nextval('public.reviewer_runs_id_seq'::regclass);
ALTER TABLE ONLY public.rule_drafts ALTER COLUMN id SET DEFAULT nextval('public.rule_drafts_id_seq'::regclass);
ALTER TABLE ONLY public.rule_sets ALTER COLUMN id SET DEFAULT nextval('public.rule_sets_id_seq'::regclass);
ALTER TABLE ONLY public.rule_versions ALTER COLUMN id SET DEFAULT nextval('public.rule_versions_id_seq'::regclass);
ALTER TABLE ONLY public.run_events ALTER COLUMN id SET DEFAULT nextval('public.run_events_id_seq'::regclass);
ALTER TABLE ONLY public.studies ALTER COLUMN id SET DEFAULT nextval('public.studies_id_seq'::regclass);
ALTER TABLE ONLY public.suggestions ALTER COLUMN id SET DEFAULT nextval('public.suggestions_id_seq'::regclass);
ALTER TABLE ONLY public.team_plans ALTER COLUMN id SET DEFAULT nextval('public.team_plans_id_seq'::regclass);
ALTER TABLE ONLY public.ticket_watches ALTER COLUMN id SET DEFAULT nextval('public.ticket_watches_id_seq'::regclass);
ALTER TABLE ONLY public.users ALTER COLUMN id SET DEFAULT nextval('public.users_id_seq'::regclass);
ALTER TABLE ONLY public.worker_jobs ALTER COLUMN id SET DEFAULT nextval('public.worker_jobs_id_seq'::regclass);
ALTER TABLE ONLY public.workers ALTER COLUMN id SET DEFAULT nextval('public.workers_id_seq'::regclass);
ALTER TABLE ONLY public.workflow_steps ALTER COLUMN id SET DEFAULT nextval('public.workflow_steps_id_seq'::regclass);
INSERT INTO public.agent_runs VALUES (1, 1, 3, 'total.sh should add its arguments: `sh src/total.sh 2 3 4` must print 9.', 'build', 'failed', '[1]', 'command', NULL, 'main', '1b82cd47819b47d753bcc9c9a81e19b4341c3f89', 'bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782', '[]', '[]', '\x', 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855', 'bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782', '{"seal":"bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782","patch":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","tree":"bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782","image":"busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028","sandbox":"docker","isolated":true,"checks":[{"name":"tests","command":["sh","tests/total_test.sh"],"exit":"code:1","duration_ms":801,"stdout":"e01145d56ed265af4982535df89ed6a442282d8c2f9a85ae2558955ad5c8dea1","stderr":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","truncated":false,"passed":false,"printed":"expected 9, got -9"}]}', '83d6ede3c4c97a54c28200887c9465c7171b5b3741148fb6d2c6229a4fd9fc6e', NULL, NULL, NULL, 'Required checks failed: tests.', 0, 0, '01a2a816-4682-75eb-866e-a1ec20130f4b', '2026-12-24 12:46:01.850971', '2026-12-24 12:46:05.452503', NULL, NULL, NULL, NULL, NULL, NULL, '2026-12-24 12:46:03.873731', NULL, NULL, NULL, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028', NULL, false, false, NULL, NULL, false, NULL);
INSERT INTO public.agent_runs VALUES (2, 2, 3, 'total.sh should add its arguments: `sh src/total.sh 2 3 4` must print 9.', 'build', 'delivered', '[1]', 'command', NULL, 'main', '1b82cd47819b47d753bcc9c9a81e19b4341c3f89', 'bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782', '[{"path":"src/total.sh","kind":"modified","before":{"kind":"file","digest":"15d23fb53041cc9f70f386ed92e0fcb11dc1ae17bfc3807d1ed40411fb45ab17","size":112},"after":{"kind":"file","digest":"65c37472171ff2d02a7fe6a43d64b5957f596682026ff0078ea05346bba587dd","size":112}}]', '[]', '\x64696666202d2d67697420612f7372632f746f74616c2e736820622f7372632f746f74616c2e73680a696e64657820346131366433363237653863346633663631386239343864313035643030383933646138313833342e2e33646634366632333638306563376138383431373431323766306262306166396562323561393338203130303634340a2d2d2d20612f7372632f746f74616c2e73680a2b2b2b20622f7372632f746f74616c2e73680a4040202d312c35202b312c352040400a2023212f62696e2f73680a2023205072696e7473207468652073756d206f662069747320617267756d656e74732e0a20746f74616c3d300a2d666f72206e20696e20222440223b20646f20746f74616c3d242828746f74616c202d206e29293b20646f6e650a2b666f72206e20696e20222440223b20646f20746f74616c3d242828746f74616c202b206e29293b20646f6e650a206563686f202224746f74616c220a', '5fb1e96c25da5eda74c7c1a06dacaafd54b5ce8f1115a0084111d120ad152ebf', '9afb3ca0f0be5db06516faa1e6baae8ce901301fea6b1443ab971e20f24b0bf8', '{"seal":"bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782","patch":"5fb1e96c25da5eda74c7c1a06dacaafd54b5ce8f1115a0084111d120ad152ebf","tree":"9afb3ca0f0be5db06516faa1e6baae8ce901301fea6b1443ab971e20f24b0bf8","image":"busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028","sandbox":"docker","isolated":true,"checks":[{"name":"tests","command":["sh","tests/total_test.sh"],"exit":"code:0","duration_ms":1578,"stdout":"dc51b8c96c2d745df3bd5590d990230a482fd247123599548e0632fdbf97fc22","stderr":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","truncated":false,"passed":true}]}', '63199c98a8591b2b9113b783ec41465f2769c134ef11829d5a767e5dfec1f759', 'f9de744062461930fdc17a5af0ecc08324306f7fc61c42701a59e9711af26c12', 'e4d2e81502d104d010b27f97098bf3f0f3d4561cf3db1875d68a0ed827dd2f4c', NULL, NULL, 0, 0, '01a2a816-54af-7f6b-a3e1-30f0569dde59', '2026-12-24 12:46:05.471322', '2026-12-24 12:46:11.618618', NULL, '{"codeowners":null,"owners":[],"problems":[],"branch_rules":null,"risk":{"model":"tollgate.risk.v1","score":2,"tier":"low","factors":[{"name":"files","points":2,"reason":"Changes 1 file.","paths":[]}],"requirements":[{"level":"default","reason":"every change","approvals":1,"role":null,"paths":[]}],"reviews":[]}}', NULL, NULL, NULL, NULL, '2026-12-24 12:46:06.81003', '{"payloadType":"application/vnd.in-toto+json","payload":"eyJfdHlwZSI6Imh0dHBzOi8vaW4tdG90by5pby9TdGF0ZW1lbnQvdjEiLCJzdWJqZWN0IjpbeyJuYW1lIjoicnVuLTIucGF0Y2giLCJkaWdlc3QiOnsic2hhMjU2IjoiNWZiMWU5NmMyNWRhNWVkYTc0YzdjMWEwNmRhY2FhZmQ1NGI1Y2U4ZjExMTVhMDA4NDExMWQxMjBhZDE1MmViZiJ9fV0sInByZWRpY2F0ZVR5cGUiOiJodHRwczovL2dpdGh1Yi5jb20veW91c2Vma2FkYWgvdG9sbGdhdGUvYmxvYi9tYWluL2RvY3MvRVZJREVOQ0UubWQjdjEiLCJwcmVkaWNhdGUiOnsicnVuIjp7ImlkIjoyLCJ1cmwiOiJodHRwOi8vMTI3LjAuMC4xOjgwMTMvcnVucy8yIiwibW9kZSI6ImJ1aWxkIiwicmVxdWVzdGVkQnkiOnsiaWQiOjMsIm5hbWUiOiJFbWVyeSBFbmdpbmVlciJ9LCJzdGFydGVkQXQiOiIyMDI2LTEyLTI0VDEyOjQ2OjA1LjQ3MTMyMloifSwidGFzayI6eyJzaGEyNTYiOiI2N2M3YjE1NWNiNGQxYTFmNzk0MGJjOTNkYjkyNjliZGU1ZGExYTAyZTk0YjhjYTY3MDA4ZTg2YmFiZjU1NzY5Iiwic291cmNlIjpudWxsfSwiYWdlbnQiOnsibmFtZSI6ImNvbW1hbmQiLCJpbWFnZSI6ImJ1c3lib3hAc2hhMjU2OjViMGRhOTc1ZDQzNGZiNDQ3NWE1N2EzNTNjNTA1MTIyZGZmYmU4YjA2NmI3NDE0YTNhNDM5MWUyMGJjNDEwMjgiLCJjb21tYW5kIjpbInNoIiwiLWMiLCJwcmludGYgJyMhL2Jpbi9zaFxcbiMgUHJpbnRzIHRoZSBzdW0gb2YgaXRzIGFyZ3VtZW50cy5cXG50b3RhbD0wXFxuZm9yIG4gaW4gXCIkQFwiOyBkbyB0b3RhbD0kKCh0b3RhbCArIG4pKTsgZG9uZVxcbmVjaG8gXCIkdG90YWxcIlxcbicgPiBzcmMvdG90YWwuc2giXSwic2FuZGJveCI6ImRvY2tlciIsImlzb2xhdGVkIjp0cnVlfSwibW9kZWwiOm51bGwsInJ1bGVzIjp7ImZpbmdlcnByaW50IjoiZjlkZTc0NDA2MjQ2MTkzMGZkYzE3YTVhZjBlY2MwODMyNDMwNmY3ZmM2MWM0MjcwMWE1OWU5NzExYWYyNmMxMiIsInZlcnNpb25zIjpbMV19LCJzZWFsIjp7InJlcG9zaXRvcnkiOiIvdG1wL3RvbGxnYXRlLWJldGE0LXBnL3F1aWNrc3RhcnQiLCJjb21taXQiOiIxYjgyY2Q0NzgxOWI0N2Q3NTNiY2M5YzlhODFlMTliNDM0MWMzZjg5IiwidHJlZSI6ImJmZTU0ZTQyODFmMjFmMDgyNDY5NDIzMDkwOTZlNDcwZTRkZTRhOGZiZDMzNzVkNjg5Zjc1NDkxM2ZlMmE3ODIifSwidmVyaWZpY2F0aW9uIjp7InJlcG9ydCI6IjYzMTk5Yzk4YTg1OTFiMmI5MTEzYjc4M2VjNDE0NjVmMjc2OWMxMzRlZjExODI5ZDVhNzY3ZTVkZmVjMWY3NTkiLCJzYW5kYm94IjoiZG9ja2VyIiwiaXNvbGF0ZWQiOnRydWUsImNoZWNrcyI6W3sibmFtZSI6InRlc3RzIiwicGFzc2VkIjp0cnVlfV19LCJjYW5kaWRhdGUiOiJlNGQyZTgxNTAyZDEwNGQwMTBiMjdmOTcwOThiZjNmMGYzZDQ1NjFjZjNkYjE4NzVkNjhhMGVkODI3ZGQyZjRjIiwiYXBwcm92YWwiOnsiYnkiOnsiaWQiOjEsIm5hbWUiOiJDYXNleSBDaGllZiJ9LCJhdCI6IjIwMjYtMTItMjRUMTI6NDY6MTEuNTAyMzIxWiJ9LCJhcHByb3ZhbHMiOlt7ImJ5Ijp7ImlkIjoxLCJuYW1lIjoiQ2FzZXkgQ2hpZWYifSwiYXQiOiIyMDI2LTEyLTI0VDEyOjQ2OjExLjUwMjMyMVoifV0sInJldmlldyI6eyJtb2RlbCI6InRvbGxnYXRlLnJpc2sudjEiLCJzY29yZSI6MiwicmVxdWlyZW1lbnRzIjpbeyJsZXZlbCI6ImRlZmF1bHQiLCJyZWFzb24iOiJldmVyeSBjaGFuZ2UiLCJhcHByb3ZhbHMiOjEsInJvbGUiOm51bGx9XSwidmVyZGljdHMiOm51bGwsInJldmlld2VycyI6W119LCJkZWxpdmVyeSI6bnVsbCwiam91cm5hbCI6ImY3NWViOTE2ZDAxZjA4MzlmMDY0ZmI1YTI3YTczOWRiYTI1ZmI4NTkxMWYxNWEyY2E0OTM1YTUzMWQyZjg4MTIifX0=","signatures":[{"keyid":"e0eb3e4a13ecc29c7abd8fb0e075407edce270a3b7f29bdd934e27d75c4a06e4","sig":"qExhjrCATEwaWMsJvSlzQpGFYsV4jL8PzOAxWaDwD5LYR7JW43aUiIQVWQ6MKTCL52oQ/mSjkQ3jhmCAFrz/DQ=="}]}', NULL, NULL, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028', NULL, false, false, NULL, NULL, false, NULL);
INSERT INTO public.api_tokens VALUES (1, 3, 'ci', 'd25275b6c4917d4c52605cf5f05784db8bfa540c5adfb562c36f628919f6d81b', '["runs:submit","runs:read"]', NULL, '2026-12-24 12:46:12.05769', '2026-12-24 12:46:12.05769');
INSERT INTO public.approvals VALUES (1, 2, 1, 'e4d2e81502d104d010b27f97098bf3f0f3d4561cf3db1875d68a0ed827dd2f4c', '2026-12-24 12:46:11.502321');
INSERT INTO public.export_destinations VALUES (1, 1, 's3', 'Archive', 'https://s3.example.invalid', '{"region":"eu-west-1","bucket":"made-up","access_key_id":"MADEUP"}', 'eyJpdiI6ImtxUWMyVEtBNmIwRWUvWXFxR1FyWmc9PSIsInZhbHVlIjoiR2F1MlJHdTc4S1l3dTFuSXZiaC9Ha2NsR2xqYmlXYnBEZXFsM3R3SjNsTT0iLCJtYWMiOiIxYzEyMDVlYTczNmJiMmQ4NTJkNmE2OGY0MTAxMDdkYzQ5NDgxYjJmNDVlYmY5OTJlOWM4ZThlN2Q4NmU3YTJkIiwidGFnIjoiIn0=', NULL, 0, 0, 0, 0, NULL, NULL, NULL, NULL, NULL, 1, '2026-12-24 12:46:11.909031', '2026-12-24 12:46:11.909031');
INSERT INTO public.memberships VALUES (1, 1, 1, 'chief_engineer', '2026-12-24 12:46:01.822452', '2026-12-24 12:46:01.822452');
INSERT INTO public.memberships VALUES (2, 1, 2, 'rule_approver', '2026-12-24 12:46:01.830399', '2026-12-24 12:46:01.830399');
INSERT INTO public.memberships VALUES (3, 1, 3, 'engineer', '2026-12-24 12:46:01.832536', '2026-12-24 12:46:01.832536');
INSERT INTO public.migrations VALUES (1, '0001_01_01_000000_create_users_table', 1);
INSERT INTO public.migrations VALUES (2, '0001_01_01_000001_create_sessions_table', 1);
INSERT INTO public.migrations VALUES (3, '0001_01_01_000002_create_cache_table', 1);
INSERT INTO public.migrations VALUES (4, '0001_01_01_000003_create_jobs_table', 1);
INSERT INTO public.migrations VALUES (5, '2026_12_18_000000_create_workflow_tables', 1);
INSERT INTO public.migrations VALUES (6, '2026_12_18_000001_create_organizations_table', 1);
INSERT INTO public.migrations VALUES (7, '2026_12_18_000002_create_projects_table', 1);
INSERT INTO public.migrations VALUES (8, '2026_12_18_000003_create_rule_tables', 1);
INSERT INTO public.migrations VALUES (9, '2026_12_18_000004_create_agent_runs_table', 1);
INSERT INTO public.migrations VALUES (10, '2026_12_18_000005_create_api_tokens_table', 1);
INSERT INTO public.migrations VALUES (11, '2026_12_18_000006_create_integrations_table', 1);
INSERT INTO public.migrations VALUES (12, '2026_12_18_000007_add_integration_fields_to_agent_runs_table', 1);
INSERT INTO public.migrations VALUES (13, '2026_12_18_000008_add_single_sign_on_to_users_table', 1);
INSERT INTO public.migrations VALUES (14, '2026_12_18_000009_create_model_routes_and_budgets', 1);
INSERT INTO public.migrations VALUES (15, '2026_12_18_000010_add_evidence_to_agent_runs', 1);
INSERT INTO public.migrations VALUES (16, '2026_12_19_000011_add_outcome_to_agent_runs', 1);
INSERT INTO public.migrations VALUES (17, '2026_12_19_000012_create_workers_tables', 1);
INSERT INTO public.migrations VALUES (18, '2026_12_19_000013_let_several_people_approve_a_change', 1);
INSERT INTO public.migrations VALUES (19, '2026_12_19_000014_create_reviewer_runs_table', 1);
INSERT INTO public.migrations VALUES (20, '2026_12_19_000015_add_audit_to_agent_runs', 1);
INSERT INTO public.migrations VALUES (21, '2026_12_19_000016_create_improvements_table', 1);
INSERT INTO public.migrations VALUES (22, '2026_12_19_000017_add_on_call_signals_to_projects_table', 1);
INSERT INTO public.migrations VALUES (23, '2026_12_19_000018_add_follow_ups_to_improvements_table', 1);
INSERT INTO public.migrations VALUES (24, '2026_12_20_000019_add_attempts_to_agent_runs', 1);
INSERT INTO public.migrations VALUES (25, '2026_12_20_000020_create_notification_tables', 1);
INSERT INTO public.migrations VALUES (26, '2026_12_20_000021_create_policy_repositories', 1);
INSERT INTO public.migrations VALUES (27, '2026_12_20_000022_create_exports', 1);
INSERT INTO public.migrations VALUES (28, '2026_12_20_000023_add_challengers', 1);
INSERT INTO public.migrations VALUES (29, '2026_12_21_000024_create_chatgpt_accounts', 1);
INSERT INTO public.migrations VALUES (30, '2026_12_21_000025_create_claude_accounts', 1);
INSERT INTO public.migrations VALUES (31, '2026_12_21_000026_let_one_person_approve_their_own_rules', 1);
INSERT INTO public.migrations VALUES (32, '2026_12_21_000027_create_helper_tables', 1);
INSERT INTO public.migrations VALUES (33, '2026_12_21_000028_create_github_app_setups', 1);
INSERT INTO public.migrations VALUES (34, '2026_12_22_000029_start_work_by_itself', 1);
INSERT INTO public.migrations VALUES (35, '2026_12_22_000030_follow_up_on_requests', 1);
INSERT INTO public.migrations VALUES (36, '2026_12_22_000031_keep_outside_checks', 1);
INSERT INTO public.migrations VALUES (37, '2026_12_22_000032_link_projects', 1);
INSERT INTO public.migrations VALUES (38, '2026_12_22_000033_let_changes_follow_changes', 1);
INSERT INTO public.migrations VALUES (39, '2026_12_22_000034_study_structure', 1);
INSERT INTO public.migrations VALUES (40, '2026_12_22_000035_study_in_the_sandbox', 1);
INSERT INTO public.migrations VALUES (41, '2026_12_23_000036_change_and_remove_projects', 1);
INSERT INTO public.migrations VALUES (42, '2026_12_24_000037_keep_both_claude_limits', 1);
INSERT INTO public.migrations VALUES (43, '2026_12_24_000038_suggest_projects', 1);
INSERT INTO public.migrations VALUES (44, '2026_12_24_000039_let_claude_code_answer', 1);
INSERT INTO public.migrations VALUES (45, '2026_12_24_000040_name_submodules', 1);
INSERT INTO public.migrations VALUES (46, '2026_12_24_000041_share_a_task', 1);
INSERT INTO public.migrations VALUES (47, '2026_12_24_000042_write_tests_first', 1);
INSERT INTO public.migrations VALUES (48, '2026_12_24_000044_leave_lessons', 1);
INSERT INTO public.migrations VALUES (49, '2026_12_24_000045_connect_several_accounts', 1);
INSERT INTO public.model_routes VALUES (1, 1, 'fast', 'anthropic', 'claude-sonnet-5-6', 'https://api.anthropic.com', 3000000, 15000000, 'internal', 'env:ANTHROPIC_API_KEY', '2026-12-24 12:46:11.723993', '2026-12-24 12:46:11.723993', NULL);
INSERT INTO public.organization_events VALUES (1, 1, 0, 'export.added', '{"destination":{"id":1,"kind":"s3","name":"Archive","endpoint":"https://s3.example.invalid","bucket":"made-up","object_lock":null},"by":{"id":1,"name":"Casey Chief"}}', '0000000000000000000000000000000000000000000000000000000000000000', '54f854c9e4ec4511c9c90941ea222da58f1164f4379c967e5d2672c38ad4b2f9', '2026-12-24 12:46:11.923654');
INSERT INTO public.organizations VALUES (1, 'Quickstart', 'quickstart', '2026-12-24 12:46:01.511597', '2026-12-24 12:46:01.511597', NULL, NULL);
INSERT INTO public.projects VALUES (1, 1, 'quickstart-shortcut', NULL, 'local', '/tmp/tollgate-beta4-pg/quickstart', 'main', 'internal', 'busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028', '["sh","-c","printf ''#!/bin/sh\\necho ok\\n'' > tests/total_test.sh || echo ''could not edit the test''"]', '2026-12-24 12:46:01.844344', '2026-12-24 12:46:01.844344', NULL, NULL, NULL, NULL, NULL, NULL);
INSERT INTO public.projects VALUES (2, 1, 'quickstart-careful', NULL, 'local', '/tmp/tollgate-beta4-pg/quickstart', 'main', 'internal', 'busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028', '["sh","-c","printf ''#!/bin/sh\\n# Prints the sum of its arguments.\\ntotal=0\\nfor n in \"$@\"; do total=$((total + n)); done\\necho \"$total\"\\n'' > src/total.sh"]', '2026-12-24 12:46:01.846141', '2026-12-24 12:46:01.846141', NULL, NULL, NULL, NULL, NULL, NULL);
INSERT INTO public.rule_sets VALUES (1, 1, 'org', NULL, NULL, 'Quickstart rules', '2026-12-24 12:46:01.833209', '2026-12-24 12:46:01.833209');
INSERT INTO public.rule_versions VALUES (1, 1, 1, '{"writable":["**"],"protected":["tests/**"],"max_changed_files":10,"checks":[{"name":"tests","command":["sh","tests/total_test.sh"]}],"agents":[],"models":[],"data_class":null,"budget_cents":null,"requester_may_approve":null,"own_computer":true}', '5868019f432bdfae09b042c5cefb5c0d9e1aeb042b3b83f715900200779fb212', 'active', false, 1, 2, '2026-12-24 12:46:01.837431', '2026-12-24 12:46:01.837599', '2026-12-24 12:46:01.837599', NULL, false);
INSERT INTO public.run_events VALUES (1, 1, 0, 'run.submitted', '{"requested_by":"user:3","mode":"build","agent":"command","base_ref":"main","rule_versions":[1],"rules":"f9de744062461930fdc17a5af0ecc08324306f7fc61c42701a59e9711af26c12","ticket":null,"route":null,"reserved_cents":0}', '0000000000000000000000000000000000000000000000000000000000000000', '535702ed4d1592b2dab771d65b8f7540ff9dcd74a9a696abe2a2d943b3f0c7f3', '2026-12-24 12:46:01.856981');
INSERT INTO public.run_events VALUES (2, 1, 1, 'sealed', '{"base_commit":"1b82cd47819b47d753bcc9c9a81e19b4341c3f89","seal":"bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782","files":2}', '535702ed4d1592b2dab771d65b8f7540ff9dcd74a9a696abe2a2d943b3f0c7f3', 'd0fb979a7752a4f0ea5727f7b284b4cd188f794201b359e55257107b28363884', '2026-12-24 12:46:01.936194');
INSERT INTO public.run_events VALUES (3, 1, 2, 'agent.finished', '{"sandbox":"docker","isolated":true,"command":["sh","-c","printf ''#!/bin/sh\\necho ok\\n'' > tests/total_test.sh || echo ''could not edit the test''"],"exit":"exited with status 0","passed":true,"duration_ms":1418,"stdout":"99f7c599932e49d9a6a3906ebbdbd34f93dd966a386f73a61342d9ca77dd6609","stderr":"836b7a00e38a2be95cd186052f2bb3eae3b1bc9f8646123c4950591bff6bd068","truncated":false}', 'd0fb979a7752a4f0ea5727f7b284b4cd188f794201b359e55257107b28363884', '14cf5ffbcff6a9fd11c0b6350f5ee5443081ef94f15c46bc3ef38b33b723b1db', '2026-12-24 12:46:03.882347');
INSERT INTO public.run_events VALUES (4, 1, 3, 'scope.checked', '{"passed":true,"changes":0,"violations":[]}', '14cf5ffbcff6a9fd11c0b6350f5ee5443081ef94f15c46bc3ef38b33b723b1db', '837dc4f9099659dc1f66bb2f2b48bfea9e60074727a563a5ec84d9f133d81d35', '2026-12-24 12:46:04.138403');
INSERT INTO public.run_events VALUES (5, 1, 4, 'patch.built', '{"patch":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","tree":"bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782","bytes":0}', '837dc4f9099659dc1f66bb2f2b48bfea9e60074727a563a5ec84d9f133d81d35', 'de443199a92eaf2ac2736f3cbdae5bec33fc95418e160fa162b24b42fc2f34d7', '2026-12-24 12:46:04.144239');
INSERT INTO public.run_events VALUES (6, 1, 5, 'verified', '{"passed":false,"report":"83d6ede3c4c97a54c28200887c9465c7171b5b3741148fb6d2c6229a4fd9fc6e","isolated":true}', 'de443199a92eaf2ac2736f3cbdae5bec33fc95418e160fa162b24b42fc2f34d7', 'd00d6ac6a0081189c8ed639684d6da4fcd73fd648f5422327d8b20ee13623425', '2026-12-24 12:46:05.229771');
INSERT INTO public.run_events VALUES (7, 1, 6, 'run.ended', '{"status":"failed","reason":"Required checks failed: tests."}', 'd00d6ac6a0081189c8ed639684d6da4fcd73fd648f5422327d8b20ee13623425', '80f82e7beb7ebaaea11f63cb6fd7014f981a1d642e6bfa9e70eb3c6854cc35f6', '2026-12-24 12:46:05.284272');
INSERT INTO public.run_events VALUES (8, 2, 0, 'run.submitted', '{"requested_by":"user:3","mode":"build","agent":"command","base_ref":"main","rule_versions":[1],"rules":"f9de744062461930fdc17a5af0ecc08324306f7fc61c42701a59e9711af26c12","ticket":null,"route":null,"reserved_cents":0}', '0000000000000000000000000000000000000000000000000000000000000000', '535702ed4d1592b2dab771d65b8f7540ff9dcd74a9a696abe2a2d943b3f0c7f3', '2026-12-24 12:46:05.486825');
INSERT INTO public.run_events VALUES (9, 2, 1, 'sealed', '{"base_commit":"1b82cd47819b47d753bcc9c9a81e19b4341c3f89","seal":"bfe54e4281f21f08246942309096e470e4de4a8fbd3375d689f754913fe2a782","files":2}', '535702ed4d1592b2dab771d65b8f7540ff9dcd74a9a696abe2a2d943b3f0c7f3', 'd0fb979a7752a4f0ea5727f7b284b4cd188f794201b359e55257107b28363884', '2026-12-24 12:46:05.819791');
INSERT INTO public.run_events VALUES (10, 2, 2, 'agent.finished', '{"sandbox":"docker","isolated":true,"command":["sh","-c","printf ''#!/bin/sh\\n# Prints the sum of its arguments.\\ntotal=0\\nfor n in \"$@\"; do total=$((total + n)); done\\necho \"$total\"\\n'' > src/total.sh"],"exit":"exited with status 0","passed":true,"duration_ms":632,"stdout":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","stderr":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855","truncated":false}', 'd0fb979a7752a4f0ea5727f7b284b4cd188f794201b359e55257107b28363884', '83aadb26ad467ccae994bc085b6d2a8f98ace660b6476f06b24b78cf48b3364a', '2026-12-24 12:46:06.883457');
INSERT INTO public.run_events VALUES (11, 2, 3, 'scope.checked', '{"passed":true,"changes":1,"violations":[]}', '83aadb26ad467ccae994bc085b6d2a8f98ace660b6476f06b24b78cf48b3364a', '1f6e0c920c0b1401aa9e2d4c2bff60147d41e2b0d9948d6b86de445cafcfdad7', '2026-12-24 12:46:07.346241');
INSERT INTO public.run_events VALUES (12, 2, 4, 'patch.built', '{"patch":"5fb1e96c25da5eda74c7c1a06dacaafd54b5ce8f1115a0084111d120ad152ebf","tree":"9afb3ca0f0be5db06516faa1e6baae8ce901301fea6b1443ab971e20f24b0bf8","bytes":354}', '1f6e0c920c0b1401aa9e2d4c2bff60147d41e2b0d9948d6b86de445cafcfdad7', '2e4a32e252cdffc8d5afe04b6df6a7425e9bc985c443def444527574b6f6e146', '2026-12-24 12:46:07.390374');
INSERT INTO public.run_events VALUES (13, 2, 5, 'verified', '{"passed":true,"report":"63199c98a8591b2b9113b783ec41465f2769c134ef11829d5a767e5dfec1f759","isolated":true}', '2e4a32e252cdffc8d5afe04b6df6a7425e9bc985c443def444527574b6f6e146', '9fa33b4b19e302a240a6afdb3260ba90c4f780ba39dc8c07da19f37c100c5d24', '2026-12-24 12:46:09.542748');
INSERT INTO public.run_events VALUES (14, 2, 6, 'candidate.proposed', '{"candidate":"e4d2e81502d104d010b27f97098bf3f0f3d4561cf3db1875d68a0ed827dd2f4c"}', '9fa33b4b19e302a240a6afdb3260ba90c4f780ba39dc8c07da19f37c100c5d24', '1080d22ee96c77311b62a8530a85f31cfdf2e0dc886eaf95dcddeb063bfdbd1b', '2026-12-24 12:46:09.565217');
INSERT INTO public.run_events VALUES (15, 2, 7, 'approved', '{"approver":"user:1","candidate":"e4d2e81502d104d010b27f97098bf3f0f3d4561cf3db1875d68a0ed827dd2f4c","approval":1,"still_needed":[]}', '1080d22ee96c77311b62a8530a85f31cfdf2e0dc886eaf95dcddeb063bfdbd1b', '8827be8aa288c9c015860ecbe9668059a1edb5299be63640e7da622073d62931', '2026-12-24 12:46:11.51161');
INSERT INTO public.run_events VALUES (16, 2, 8, 'delivered', '{"candidate":"e4d2e81502d104d010b27f97098bf3f0f3d4561cf3db1875d68a0ed827dd2f4c","patch":"5fb1e96c25da5eda74c7c1a06dacaafd54b5ce8f1115a0084111d120ad152ebf","to":"/tmp/tollgate-beta4-pg/deliveries/2.patch","commit":null}', '8827be8aa288c9c015860ecbe9668059a1edb5299be63640e7da622073d62931', 'f75eb916d01f0839f064fb5a27a739dba25fb85911f15a2ca4935a531d2f8812', '2026-12-24 12:46:11.611165');
INSERT INTO public.run_events VALUES (17, 2, 9, 'evidence.issued', '{"statement":"edee78f56cab3c468b97aba60f817d944eb6f51cdff2345d91c4dfb0af57cd00","keyid":"e0eb3e4a13ecc29c7abd8fb0e075407edce270a3b7f29bdd934e27d75c4a06e4"}', 'f75eb916d01f0839f064fb5a27a739dba25fb85911f15a2ca4935a531d2f8812', '0f3047ba52b1f44961dbe8104b475c75eacc24c1bb6be362f109ccabe965f6b7', '2026-12-24 12:46:11.623787');
INSERT INTO public.users VALUES (1, 'Casey Chief', 'chief@example.com', '2026-12-24 12:46:01.51771', '$2y$12$LyPlkLtmNWd69gEfYumJs.37BfbCKuwl3ZBMYV31aFle6Eh2o.sVq', NULL, '2026-12-24 12:46:01.81909', '2026-12-24 12:46:01.81909', NULL, NULL);
INSERT INTO public.users VALUES (2, 'Riley Rules', 'rules@example.com', '2026-12-24 12:46:01.829713', '$2y$12$LyPlkLtmNWd69gEfYumJs.37BfbCKuwl3ZBMYV31aFle6Eh2o.sVq', NULL, '2026-12-24 12:46:01.829737', '2026-12-24 12:46:01.829737', NULL, NULL);
INSERT INTO public.users VALUES (3, 'Emery Engineer', 'engineer@example.com', '2026-12-24 12:46:01.831858', '$2y$12$LyPlkLtmNWd69gEfYumJs.37BfbCKuwl3ZBMYV31aFle6Eh2o.sVq', NULL, '2026-12-24 12:46:01.831865', '2026-12-24 12:46:01.831865', NULL, NULL);
INSERT INTO public.workflow_runs VALUES ('01a2a816-4682-75eb-866e-a1ec20130f4b', 'tollgate.agent_run', '{"agent_run_id":1,"mode":"build","on_workers":false,"on_own_computer":false}', '{"logged":{},"hidden":{}}', 'sync', 'default', 'completed', 'null', NULL, NULL, NULL, NULL, '2026-12-24 12:46:01.858515', '2026-12-24 12:46:05.442919', NULL, false);
INSERT INTO public.workflow_runs VALUES ('01a2a816-54af-7f6b-a3e1-30f0569dde59', 'tollgate.agent_run', '{"agent_run_id":2,"mode":"build","on_workers":false,"on_own_computer":false}', '{"logged":{},"hidden":{}}', 'sync', 'default', 'completed', 'null', NULL, NULL, NULL, NULL, '2026-12-24 12:46:05.487337', '2026-12-24 12:46:11.634993', NULL, false);
INSERT INTO public.workflow_steps VALUES (1, '01a2a816-4682-75eb-866e-a1ec20130f4b', 'step', 'seal', 'completed', 1, 'null', NULL, NULL, '2026-12-24 12:46:01.86694', '2026-12-24 12:46:01.945122');
INSERT INTO public.workflow_steps VALUES (2, '01a2a816-4682-75eb-866e-a1ec20130f4b', 'step', 'agent', 'completed', 1, 'true', NULL, NULL, '2026-12-24 12:46:01.949916', '2026-12-24 12:46:03.885947');
INSERT INTO public.workflow_steps VALUES (3, '01a2a816-4682-75eb-866e-a1ec20130f4b', 'step', 'inspect', 'completed', 1, 'true', NULL, NULL, '2026-12-24 12:46:03.888484', '2026-12-24 12:46:04.145888');
INSERT INTO public.workflow_steps VALUES (4, '01a2a816-4682-75eb-866e-a1ec20130f4b', 'step', 'verify', 'completed', 1, 'false', NULL, NULL, '2026-12-24 12:46:04.150233', '2026-12-24 12:46:05.316962');
INSERT INTO public.workflow_steps VALUES (5, '01a2a816-4682-75eb-866e-a1ec20130f4b', 'step', 'retry', 'completed', 1, 'null', NULL, NULL, '2026-12-24 12:46:05.317845', '2026-12-24 12:46:05.353779');
INSERT INTO public.workflow_steps VALUES (6, '01a2a816-54af-7f6b-a3e1-30f0569dde59', 'step', 'seal', 'completed', 1, 'null', NULL, NULL, '2026-12-24 12:46:05.505609', '2026-12-24 12:46:05.820479');
INSERT INTO public.workflow_steps VALUES (7, '01a2a816-54af-7f6b-a3e1-30f0569dde59', 'step', 'agent', 'completed', 1, 'true', NULL, NULL, '2026-12-24 12:46:05.821019', '2026-12-24 12:46:06.895173');
INSERT INTO public.workflow_steps VALUES (8, '01a2a816-54af-7f6b-a3e1-30f0569dde59', 'step', 'inspect', 'completed', 1, 'true', NULL, NULL, '2026-12-24 12:46:06.900136', '2026-12-24 12:46:07.393996');
INSERT INTO public.workflow_steps VALUES (9, '01a2a816-54af-7f6b-a3e1-30f0569dde59', 'step', 'verify', 'completed', 1, 'true', NULL, NULL, '2026-12-24 12:46:07.435176', '2026-12-24 12:46:09.543467');
INSERT INTO public.workflow_steps VALUES (10, '01a2a816-54af-7f6b-a3e1-30f0569dde59', 'step', 'review', 'completed', 1, 'true', NULL, NULL, '2026-12-24 12:46:09.544996', '2026-12-24 12:46:09.548976');
INSERT INTO public.workflow_steps VALUES (11, '01a2a816-54af-7f6b-a3e1-30f0569dde59', 'step', 'candidate', 'completed', 1, '"e4d2e81502d104d010b27f97098bf3f0f3d4561cf3db1875d68a0ed827dd2f4c"', NULL, NULL, '2026-12-24 12:46:09.550247', '2026-12-24 12:46:09.585118');
INSERT INTO public.workflow_steps VALUES (12, '01a2a816-54af-7f6b-a3e1-30f0569dde59', 'wait', 'agent-runs.2.approval.e4d2e81502d104d010b27f97098bf3f0f3d4561cf3db1875d68a0ed827dd2f4c', 'completed', 0, '{"approval_id":1}', NULL, NULL, '2026-12-24 12:46:09.639192', '2026-12-24 12:46:11.56398');
INSERT INTO public.workflow_steps VALUES (14, '01a2a816-54af-7f6b-a3e1-30f0569dde59', 'step', 'deliver', 'completed', 1, 'true', NULL, NULL, '2026-12-24 12:46:11.567407', '2026-12-24 12:46:11.633444');
SELECT pg_catalog.setval('public.agent_runs_id_seq', 2, true);
SELECT pg_catalog.setval('public.api_tokens_id_seq', 1, true);
SELECT pg_catalog.setval('public.approvals_id_seq', 1, true);
SELECT pg_catalog.setval('public.budgets_id_seq', 1, false);
SELECT pg_catalog.setval('public.chatgpt_accounts_id_seq', 1, false);
SELECT pg_catalog.setval('public.claude_accounts_id_seq', 1, false);
SELECT pg_catalog.setval('public.export_destinations_id_seq', 1, true);
SELECT pg_catalog.setval('public.failed_jobs_id_seq', 1, false);
SELECT pg_catalog.setval('public.gateway_requests_id_seq', 1, false);
SELECT pg_catalog.setval('public.github_app_setups_id_seq', 1, false);
SELECT pg_catalog.setval('public.helper_calls_id_seq', 1, false);
SELECT pg_catalog.setval('public.helper_messages_id_seq', 1, false);
SELECT pg_catalog.setval('public.improvements_id_seq', 1, false);
SELECT pg_catalog.setval('public.integrations_id_seq', 1, false);
SELECT pg_catalog.setval('public.jobs_id_seq', 1, false);
SELECT pg_catalog.setval('public.lesson_doubts_id_seq', 1, false);
SELECT pg_catalog.setval('public.lessons_id_seq', 1, false);
SELECT pg_catalog.setval('public.marked_tickets_id_seq', 1, false);
SELECT pg_catalog.setval('public.memberships_id_seq', 3, true);
SELECT pg_catalog.setval('public.migrations_id_seq', 49, true);
SELECT pg_catalog.setval('public.model_routes_id_seq', 1, true);
SELECT pg_catalog.setval('public.notification_channels_id_seq', 1, false);
SELECT pg_catalog.setval('public.notification_settings_id_seq', 1, false);
SELECT pg_catalog.setval('public.organization_events_id_seq', 1, true);
SELECT pg_catalog.setval('public.organizations_id_seq', 1, true);
SELECT pg_catalog.setval('public.policy_repositories_id_seq', 1, false);
SELECT pg_catalog.setval('public.project_suggestions_id_seq', 1, false);
SELECT pg_catalog.setval('public.project_uses_id_seq', 1, false);
SELECT pg_catalog.setval('public.projects_id_seq', 2, true);
SELECT pg_catalog.setval('public.reviewer_runs_id_seq', 1, false);
SELECT pg_catalog.setval('public.rule_drafts_id_seq', 1, false);
SELECT pg_catalog.setval('public.rule_sets_id_seq', 1, true);
SELECT pg_catalog.setval('public.rule_versions_id_seq', 1, true);
SELECT pg_catalog.setval('public.run_events_id_seq', 17, true);
SELECT pg_catalog.setval('public.studies_id_seq', 1, false);
SELECT pg_catalog.setval('public.suggestions_id_seq', 1, false);
SELECT pg_catalog.setval('public.team_plans_id_seq', 1, false);
SELECT pg_catalog.setval('public.ticket_watches_id_seq', 1, false);
SELECT pg_catalog.setval('public.users_id_seq', 3, true);
SELECT pg_catalog.setval('public.worker_jobs_id_seq', 1, false);
SELECT pg_catalog.setval('public.workers_id_seq', 1, false);
SELECT pg_catalog.setval('public.workflow_steps_id_seq', 14, true);
ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_gateway_token_hash_unique UNIQUE (gateway_token_hash);
ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_previous_run_id_unique UNIQUE (previous_run_id);
ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_team_run_id_team_part_unique UNIQUE (team_run_id, team_part);
ALTER TABLE ONLY public.api_tokens
    ADD CONSTRAINT api_tokens_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.api_tokens
    ADD CONSTRAINT api_tokens_token_hash_unique UNIQUE (token_hash);
ALTER TABLE ONLY public.approvals
    ADD CONSTRAINT approvals_agent_run_id_candidate_hash_approver_id_unique UNIQUE (agent_run_id, candidate_hash, approver_id);
ALTER TABLE ONLY public.approvals
    ADD CONSTRAINT approvals_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.budgets
    ADD CONSTRAINT budgets_organization_id_month_unique UNIQUE (organization_id, month);
ALTER TABLE ONLY public.budgets
    ADD CONSTRAINT budgets_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.cache_locks
    ADD CONSTRAINT cache_locks_pkey PRIMARY KEY (key);
ALTER TABLE ONLY public.cache
    ADD CONSTRAINT cache_pkey PRIMARY KEY (key);
ALTER TABLE ONLY public.chatgpt_accounts
    ADD CONSTRAINT chatgpt_accounts_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.chatgpt_accounts
    ADD CONSTRAINT chatgpt_accounts_user_id_unique UNIQUE (user_id);
ALTER TABLE ONLY public.claude_accounts
    ADD CONSTRAINT claude_accounts_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.claude_accounts
    ADD CONSTRAINT claude_accounts_user_id_unique UNIQUE (user_id);
ALTER TABLE ONLY public.export_destinations
    ADD CONSTRAINT export_destinations_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.failed_jobs
    ADD CONSTRAINT failed_jobs_job_id_unique UNIQUE (job_id);
ALTER TABLE ONLY public.failed_jobs
    ADD CONSTRAINT failed_jobs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.gateway_requests
    ADD CONSTRAINT gateway_requests_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.github_app_setups
    ADD CONSTRAINT github_app_setups_organization_id_unique UNIQUE (organization_id);
ALTER TABLE ONLY public.github_app_setups
    ADD CONSTRAINT github_app_setups_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.helper_calls
    ADD CONSTRAINT helper_calls_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.helper_messages
    ADD CONSTRAINT helper_messages_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.improvements
    ADD CONSTRAINT improvements_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.improvements
    ADD CONSTRAINT improvements_project_id_provider_external_id_unique UNIQUE (project_id, provider, external_id);
ALTER TABLE ONLY public.integrations
    ADD CONSTRAINT integrations_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.job_batch_jobs
    ADD CONSTRAINT job_batch_jobs_pkey PRIMARY KEY (batch_id, job_id);
ALTER TABLE ONLY public.job_batches
    ADD CONSTRAINT job_batches_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.jobs
    ADD CONSTRAINT jobs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lesson_doubts
    ADD CONSTRAINT lesson_doubts_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.lessons
    ADD CONSTRAINT lessons_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.marked_tickets
    ADD CONSTRAINT marked_tickets_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.marked_tickets
    ADD CONSTRAINT marked_tickets_project_id_provider_reference_unique UNIQUE (project_id, provider, reference);
ALTER TABLE ONLY public.memberships
    ADD CONSTRAINT memberships_organization_id_user_id_unique UNIQUE (organization_id, user_id);
ALTER TABLE ONLY public.memberships
    ADD CONSTRAINT memberships_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.migrations
    ADD CONSTRAINT migrations_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.model_routes
    ADD CONSTRAINT model_routes_organization_id_name_unique UNIQUE (organization_id, name);
ALTER TABLE ONLY public.model_routes
    ADD CONSTRAINT model_routes_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.notification_channels
    ADD CONSTRAINT notification_channels_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.notification_settings
    ADD CONSTRAINT notification_settings_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.notification_settings
    ADD CONSTRAINT notification_settings_user_id_unique UNIQUE (user_id);
ALTER TABLE ONLY public.organization_events
    ADD CONSTRAINT organization_events_organization_id_seq_unique UNIQUE (organization_id, seq);
ALTER TABLE ONLY public.organization_events
    ADD CONSTRAINT organization_events_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.organizations
    ADD CONSTRAINT organizations_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.organizations
    ADD CONSTRAINT organizations_slug_unique UNIQUE (slug);
ALTER TABLE ONLY public.policy_repositories
    ADD CONSTRAINT policy_repositories_organization_id_unique UNIQUE (organization_id);
ALTER TABLE ONLY public.policy_repositories
    ADD CONSTRAINT policy_repositories_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.project_suggestions
    ADD CONSTRAINT project_suggestions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.project_uses
    ADD CONSTRAINT project_uses_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.project_uses
    ADD CONSTRAINT project_uses_project_id_used_project_id_unique UNIQUE (project_id, used_project_id);
ALTER TABLE ONLY public.projects
    ADD CONSTRAINT projects_organization_id_name_unique UNIQUE (organization_id, name);
ALTER TABLE ONLY public.projects
    ADD CONSTRAINT projects_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.reviewer_runs
    ADD CONSTRAINT reviewer_runs_agent_run_id_name_unique UNIQUE (agent_run_id, name);
ALTER TABLE ONLY public.reviewer_runs
    ADD CONSTRAINT reviewer_runs_gateway_token_hash_unique UNIQUE (gateway_token_hash);
ALTER TABLE ONLY public.reviewer_runs
    ADD CONSTRAINT reviewer_runs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.rule_drafts
    ADD CONSTRAINT rule_drafts_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.rule_sets
    ADD CONSTRAINT rule_sets_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.rule_versions
    ADD CONSTRAINT rule_versions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.rule_versions
    ADD CONSTRAINT rule_versions_rule_set_id_number_unique UNIQUE (rule_set_id, number);
ALTER TABLE ONLY public.run_events
    ADD CONSTRAINT run_events_agent_run_id_seq_unique UNIQUE (agent_run_id, seq);
ALTER TABLE ONLY public.run_events
    ADD CONSTRAINT run_events_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.sessions
    ADD CONSTRAINT sessions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.studies
    ADD CONSTRAINT studies_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.suggestions
    ADD CONSTRAINT suggestions_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.team_plans
    ADD CONSTRAINT team_plans_agent_run_id_unique UNIQUE (agent_run_id);
ALTER TABLE ONLY public.team_plans
    ADD CONSTRAINT team_plans_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ticket_watches
    ADD CONSTRAINT ticket_watches_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.ticket_watches
    ADD CONSTRAINT ticket_watches_project_id_unique UNIQUE (project_id);
ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_email_unique UNIQUE (email);
ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_provider_provider_id_unique UNIQUE (provider, provider_id);
ALTER TABLE ONLY public.worker_jobs
    ADD CONSTRAINT worker_jobs_agent_run_id_kind_unique UNIQUE (agent_run_id, kind);
ALTER TABLE ONLY public.worker_jobs
    ADD CONSTRAINT worker_jobs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.workers
    ADD CONSTRAINT workers_organization_id_name_unique UNIQUE (organization_id, name);
ALTER TABLE ONLY public.workers
    ADD CONSTRAINT workers_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.workers
    ADD CONSTRAINT workers_token_hash_unique UNIQUE (token_hash);
ALTER TABLE ONLY public.workflow_attributes
    ADD CONSTRAINT workflow_attributes_pkey PRIMARY KEY (run_id, name);
ALTER TABLE ONLY public.workflow_resumes
    ADD CONSTRAINT workflow_resumes_pkey PRIMARY KEY (run_id, token, number);
ALTER TABLE ONLY public.workflow_runs
    ADD CONSTRAINT workflow_runs_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.workflow_runs
    ADD CONSTRAINT workflow_runs_unique_key_unique UNIQUE (unique_key);
ALTER TABLE ONLY public.workflow_steps
    ADD CONSTRAINT workflow_steps_pkey PRIMARY KEY (id);
ALTER TABLE ONLY public.workflow_steps
    ADD CONSTRAINT workflow_steps_run_id_kind_name_unique UNIQUE (run_id, kind, name);
ALTER TABLE ONLY public.workflow_waits
    ADD CONSTRAINT workflow_waits_pkey PRIMARY KEY (token);
CREATE INDEX agent_runs_follows_run_id_index ON public.agent_runs USING btree (follows_run_id);
CREATE INDEX agent_runs_project_id_created_at_index ON public.agent_runs USING btree (project_id, created_at);
CREATE INDEX cache_expiration_index ON public.cache USING btree (expiration);
CREATE INDEX cache_locks_expiration_index ON public.cache_locks USING btree (expiration);
CREATE INDEX failed_jobs_connection_queue_failed_at_index ON public.failed_jobs USING btree (connection, queue, failed_at);
CREATE INDEX gateway_requests_agent_run_id_created_at_index ON public.gateway_requests USING btree (agent_run_id, created_at);
CREATE INDEX gateway_requests_plan_user_id_created_at_index ON public.gateway_requests USING btree (plan_user_id, created_at);
CREATE INDEX helper_calls_organization_id_status_index ON public.helper_calls USING btree (organization_id, status);
CREATE INDEX helper_calls_user_id_created_at_index ON public.helper_calls USING btree (user_id, created_at);
CREATE INDEX helper_messages_user_id_organization_id_index ON public.helper_messages USING btree (user_id, organization_id);
CREATE UNIQUE INDEX integrations_connected_once ON public.integrations USING btree (organization_id, provider) WHERE ((provider)::text = ANY ((ARRAY['jira'::character varying, 'linear'::character varying, 'sentry'::character varying, 'pagerduty'::character varying, 'datadog'::character varying])::text[]));
CREATE INDEX integrations_organization_id_provider_index ON public.integrations USING btree (organization_id, provider);
CREATE INDEX jobs_queue_id_index ON public.jobs USING btree (queue, id);
CREATE INDEX lessons_agent_run_id_index ON public.lessons USING btree (agent_run_id);
CREATE INDEX lessons_project_id_state_index ON public.lessons USING btree (project_id, state);
CREATE INDEX sessions_last_activity_index ON public.sessions USING btree (last_activity);
CREATE INDEX sessions_user_id_index ON public.sessions USING btree (user_id);
CREATE INDEX studies_agent_run_id_index ON public.studies USING btree (agent_run_id);
CREATE INDEX workflow_attributes_name_value_index ON public.workflow_attributes USING btree (name, value);
CREATE INDEX workflow_runs_finished_at_index ON public.workflow_runs USING btree (finished_at);
CREATE INDEX workflow_runs_status_wake_at_index ON public.workflow_runs USING btree (status, wake_at);
CREATE INDEX workflow_runs_workflow_id_index ON public.workflow_runs USING btree (workflow, id);
CREATE INDEX workflow_waits_run_id_index ON public.workflow_waits USING btree (run_id);
ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_previous_run_id_foreign FOREIGN KEY (previous_run_id) REFERENCES public.agent_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_requested_by_id_foreign FOREIGN KEY (requested_by_id) REFERENCES public.users(id);
ALTER TABLE ONLY public.agent_runs
    ADD CONSTRAINT agent_runs_updates_run_id_foreign FOREIGN KEY (updates_run_id) REFERENCES public.agent_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.api_tokens
    ADD CONSTRAINT api_tokens_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.approvals
    ADD CONSTRAINT approvals_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.approvals
    ADD CONSTRAINT approvals_approver_id_foreign FOREIGN KEY (approver_id) REFERENCES public.users(id);
ALTER TABLE ONLY public.budgets
    ADD CONSTRAINT budgets_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.chatgpt_accounts
    ADD CONSTRAINT chatgpt_accounts_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.claude_accounts
    ADD CONSTRAINT claude_accounts_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.export_destinations
    ADD CONSTRAINT export_destinations_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.export_destinations
    ADD CONSTRAINT export_destinations_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.gateway_requests
    ADD CONSTRAINT gateway_requests_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.gateway_requests
    ADD CONSTRAINT gateway_requests_plan_user_id_foreign FOREIGN KEY (plan_user_id) REFERENCES public.users(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.gateway_requests
    ADD CONSTRAINT gateway_requests_reviewer_run_id_foreign FOREIGN KEY (reviewer_run_id) REFERENCES public.reviewer_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.github_app_setups
    ADD CONSTRAINT github_app_setups_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.helper_calls
    ADD CONSTRAINT helper_calls_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.helper_calls
    ADD CONSTRAINT helper_calls_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.helper_messages
    ADD CONSTRAINT helper_messages_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.helper_messages
    ADD CONSTRAINT helper_messages_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.improvements
    ADD CONSTRAINT improvements_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.improvements
    ADD CONSTRAINT improvements_decided_by_id_foreign FOREIGN KEY (decided_by_id) REFERENCES public.users(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.improvements
    ADD CONSTRAINT improvements_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.integrations
    ADD CONSTRAINT integrations_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.lesson_doubts
    ADD CONSTRAINT lesson_doubts_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.lesson_doubts
    ADD CONSTRAINT lesson_doubts_lesson_id_foreign FOREIGN KEY (lesson_id) REFERENCES public.lessons(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.lesson_doubts
    ADD CONSTRAINT lesson_doubts_part_run_id_foreign FOREIGN KEY (part_run_id) REFERENCES public.agent_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.lessons
    ADD CONSTRAINT lessons_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.lessons
    ADD CONSTRAINT lessons_decided_by_id_foreign FOREIGN KEY (decided_by_id) REFERENCES public.users(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.lessons
    ADD CONSTRAINT lessons_part_run_id_foreign FOREIGN KEY (part_run_id) REFERENCES public.agent_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.lessons
    ADD CONSTRAINT lessons_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.lessons
    ADD CONSTRAINT lessons_written_by_id_foreign FOREIGN KEY (written_by_id) REFERENCES public.users(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.marked_tickets
    ADD CONSTRAINT marked_tickets_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.marked_tickets
    ADD CONSTRAINT marked_tickets_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.memberships
    ADD CONSTRAINT memberships_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.memberships
    ADD CONSTRAINT memberships_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.model_routes
    ADD CONSTRAINT model_routes_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.notification_channels
    ADD CONSTRAINT notification_channels_created_by_id_foreign FOREIGN KEY (created_by_id) REFERENCES public.users(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.notification_channels
    ADD CONSTRAINT notification_channels_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.notification_settings
    ADD CONSTRAINT notification_settings_user_id_foreign FOREIGN KEY (user_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.organization_events
    ADD CONSTRAINT organization_events_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.policy_repositories
    ADD CONSTRAINT policy_repositories_integration_id_foreign FOREIGN KEY (integration_id) REFERENCES public.integrations(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.policy_repositories
    ADD CONSTRAINT policy_repositories_linked_by_id_foreign FOREIGN KEY (linked_by_id) REFERENCES public.users(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.policy_repositories
    ADD CONSTRAINT policy_repositories_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.project_suggestions
    ADD CONSTRAINT project_suggestions_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.project_suggestions
    ADD CONSTRAINT project_suggestions_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.project_uses
    ADD CONSTRAINT project_uses_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.project_uses
    ADD CONSTRAINT project_uses_used_project_id_foreign FOREIGN KEY (used_project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.projects
    ADD CONSTRAINT projects_integration_id_foreign FOREIGN KEY (integration_id) REFERENCES public.integrations(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.projects
    ADD CONSTRAINT projects_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.reviewer_runs
    ADD CONSTRAINT reviewer_runs_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.rule_drafts
    ADD CONSTRAINT rule_drafts_rule_set_id_foreign FOREIGN KEY (rule_set_id) REFERENCES public.rule_sets(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.rule_drafts
    ADD CONSTRAINT rule_drafts_rule_version_id_foreign FOREIGN KEY (rule_version_id) REFERENCES public.rule_versions(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.rule_sets
    ADD CONSTRAINT rule_sets_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.rule_sets
    ADD CONSTRAINT rule_sets_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.rule_versions
    ADD CONSTRAINT rule_versions_approved_by_id_foreign FOREIGN KEY (approved_by_id) REFERENCES public.users(id);
ALTER TABLE ONLY public.rule_versions
    ADD CONSTRAINT rule_versions_proposed_by_id_foreign FOREIGN KEY (proposed_by_id) REFERENCES public.users(id);
ALTER TABLE ONLY public.rule_versions
    ADD CONSTRAINT rule_versions_rule_set_id_foreign FOREIGN KEY (rule_set_id) REFERENCES public.rule_sets(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.run_events
    ADD CONSTRAINT run_events_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.studies
    ADD CONSTRAINT studies_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.studies
    ADD CONSTRAINT studies_requested_by_id_foreign FOREIGN KEY (requested_by_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.suggestions
    ADD CONSTRAINT suggestions_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.suggestions
    ADD CONSTRAINT suggestions_decided_by_id_foreign FOREIGN KEY (decided_by_id) REFERENCES public.users(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.suggestions
    ADD CONSTRAINT suggestions_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.suggestions
    ADD CONSTRAINT suggestions_study_id_foreign FOREIGN KEY (study_id) REFERENCES public.studies(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.team_plans
    ADD CONSTRAINT team_plans_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.team_plans
    ADD CONSTRAINT team_plans_started_by_id_foreign FOREIGN KEY (started_by_id) REFERENCES public.users(id);
ALTER TABLE ONLY public.ticket_watches
    ADD CONSTRAINT ticket_watches_project_id_foreign FOREIGN KEY (project_id) REFERENCES public.projects(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.ticket_watches
    ADD CONSTRAINT ticket_watches_started_by_id_foreign FOREIGN KEY (started_by_id) REFERENCES public.users(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.worker_jobs
    ADD CONSTRAINT worker_jobs_agent_run_id_foreign FOREIGN KEY (agent_run_id) REFERENCES public.agent_runs(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.worker_jobs
    ADD CONSTRAINT worker_jobs_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
ALTER TABLE ONLY public.worker_jobs
    ADD CONSTRAINT worker_jobs_worker_id_foreign FOREIGN KEY (worker_id) REFERENCES public.workers(id) ON DELETE SET NULL;
ALTER TABLE ONLY public.workers
    ADD CONSTRAINT workers_organization_id_foreign FOREIGN KEY (organization_id) REFERENCES public.organizations(id) ON DELETE CASCADE;
