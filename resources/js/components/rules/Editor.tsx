import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { Icon, type IconName } from '../icons';
import { Logo } from '../logos';

import type {
    AutomaticDocument,
    ChallengerDocument,
    CheckSpec,
    GuideSpec,
    ImprovementsDocument,
    PathReview,
    RequestDocument,
    ReviewDocument,
    ReviewerSpec,
    RuleDocument,
    RuleOptions,
    ServiceSpec,
    TestsDocument,
} from '../../types';
import {
    EditorSection,
    Field,
    PathList,
    PillGroup,
    Segmented,
    Stepper,
    Switch,
    inputClass,
    selectClass,
} from './fields';
import type { Source } from '../projects/hears';
import { Pair } from '../teams/Pair';
import { OWN_COMPUTER, agentLabels, commandText, dataClassLabels, roleLabels, sandboxLabels } from './summary';

/** The agents Tollgate runs by itself: only these can review a change or be a challenger. */
const sandboxed = (agents: string[]) => agents.filter((agent) => agent !== OWN_COMPUTER);

/** Each kind of proposal, as the rules name it and the form offers it. */
const proposalKinds: {
    key: keyof ImprovementsDocument;
    noun: string;
    label: string;
    description: string;
    where: string;
    suggestions: string[];
}[] = [
    {
        key: 'tests',
        noun: 'test proposals',
        label: 'Propose regression tests for errors Sentry resolved',
        description: 'Needs Sentry connected, and each project’s own Sentry project chosen on its page.',
        where: 'Tests may be written to',
        suggestions: ['tests/**', 'spec/**'],
    },
    {
        key: 'alerts',
        noun: 'alert proposals',
        label: 'Propose alerts for incidents a person reported in PagerDuty',
        description:
            'When someone opened the incident, no alert caught it. Needs PagerDuty connected, and the project’s service chosen on its page.',
        where: 'Alerts may be written to',
        suggestions: ['monitoring/**', 'alerts/**', 'terraform/monitors/**'],
    },
    {
        key: 'docs',
        noun: 'runbook proposals',
        label: 'Propose runbooks for incidents monitoring raised and monitors that fired',
        description: 'From PagerDuty incidents an integration opened, and Datadog monitors that recovered.',
        where: 'Runbooks may be written to',
        suggestions: ['docs/runbooks/**', 'runbooks/**'],
    },
];

export const editorSections: { id: string; title: string; icon: IconName }[] = [
    { id: 'scope', title: 'Where agents may work', icon: 'guard' },
    { id: 'tests', title: 'Tests', icon: 'lock' },
    { id: 'checks', title: 'Checks', icon: 'check' },
    { id: 'approvals', title: 'Approvals', icon: 'people' },
    { id: 'agents', title: 'Agents and models', icon: 'models' },
    { id: 'challenger', title: 'Challenger', icon: 'analyze' },
    { id: 'automatic', title: 'By itself', icon: 'autopilot' },
    { id: 'request', title: 'Pull requests', icon: 'branch' },
    { id: 'budget', title: 'Budget', icon: 'cost' },
    { id: 'proposals', title: 'Proposals from production', icon: 'proposals' },
];

const emptyReview: ReviewDocument = { approvals: null, sensitive: [], require: [], high_risk: null };

const isEmptyReview = (review: ReviewDocument) =>
    review.approvals === null &&
    review.sensitive.length === 0 &&
    review.require.length === 0 &&
    review.high_risk === null &&
    (review.reviewers ?? []).length === 0 &&
    review.guide === undefined &&
    review.security === undefined &&
    review.attempts == null;

const nameProblem = (name: string) =>
    /^[a-z0-9][a-z0-9._-]{0,63}$/.test(name) ? null : 'Use lowercase letters, digits, dots, dashes or underscores.';

/** Why a name can't be another service's check, as the trust core reads one. */
function checkProblem(name: string): string | null {
    const start = name.trim().replace(/\*$/, '');
    if (start.trim() === '') return 'Write the check’s name.';
    if (start.includes('*')) return 'Use * only at the end.';
    const own = 'tollgate';
    if (name.trim().endsWith('*') ? own.startsWith(start.toLowerCase()) : start.toLowerCase() === own) {
        return 'This is Tollgate’s own check, which waits for the others.';
    }
    return name.length > 200 ? 'Use at most 200 characters.' : null;
}

/** Stands for the password Tollgate makes for each run. */
const PASSWORD = '{password}';

/** Services most checks need, pinned to the images Tollgate was tried with. */
const servicePresets: { logo: string; label: string; version: string; service: ServiceSpec }[] = [
    {
        logo: 'postgres',
        label: 'PostgreSQL',
        version: '17',
        service: {
            name: 'postgres',
            image: 'postgres@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325',
            port: 5432,
            env: { POSTGRES_USER: 'app', POSTGRES_DB: 'app', POSTGRES_PASSWORD: PASSWORD },
            connect: { DATABASE_URL: `postgres://app:${PASSWORD}@postgres:5432/app` },
        },
    },
    {
        logo: 'mysql',
        label: 'MySQL',
        version: '8.4',
        service: {
            name: 'mysql',
            image: 'mysql@sha256:2eefa37102820b382a2655dd5f0d3c237dc9e7101881cf8606f0552b134676ac',
            port: 3306,
            env: {
                MYSQL_DATABASE: 'app',
                MYSQL_USER: 'app',
                MYSQL_PASSWORD: PASSWORD,
                MYSQL_RANDOM_ROOT_PASSWORD: 'yes',
            },
            connect: { DATABASE_URL: `mysql://app:${PASSWORD}@mysql:3306/app` },
        },
    },
    {
        logo: 'redis',
        label: 'Redis',
        version: '7',
        service: {
            name: 'redis',
            image: 'redis@sha256:7f7d30b7fdd09467bac58198a1f166dd69789d348d4fe859cccb20e0cf287fbe',
            port: 6379,
            connect: { REDIS_URL: 'redis://redis:6379/0' },
        },
    },
];

/** The logo for a service's image, by the image's own name. */
const serviceLogo = (image: string) => {
    const repository = image.split('@')[0].split(':')[0].split('/').pop() ?? '';
    return ({ postgres: 'postgres', postgresql: 'postgres', mysql: 'mysql', redis: 'redis' } as Record<string, string>)[
        repository
    ];
};

const serviceNameProblem = (name: string) =>
    /^[a-z]([a-z0-9-]{0,30}[a-z0-9])?$/.test(name) && name !== 'localhost' && name !== 'tollgate-gateway'
        ? null
        : 'Use lowercase letters, digits and dashes, starting with a letter.';

const imageProblem = (image: string) =>
    /^[a-z0-9][a-z0-9._/:-]*@sha256:[0-9a-f]{64}$/.test(image) ? null : 'Pin the image by digest: name@sha256:…';

const reservedVariable = (name: string) => {
    const upper = name.toUpperCase();
    return (
        upper.startsWith('DOCKER_') ||
        upper.startsWith('BUILDKIT_') ||
        [
            'HOME',
            'PATH',
            'TMPDIR',
            'XDG_RUNTIME_DIR',
            'HTTP_PROXY',
            'HTTPS_PROXY',
            'NO_PROXY',
            'ALL_PROXY',
            'SSL_CERT_FILE',
            'SSL_CERT_DIR',
        ].includes(upper)
    );
};

const variableProblem = (name: string) => {
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) return 'Use letters, digits and _, not starting with a digit.';
    if (reservedVariable(name)) return `${name} changes how the sandbox starts, so it can’t be set.`;
    return null;
};

/** A command typed as one line runs in a shell, as a person would expect. */
const shellCommand = (text: string) => (text.trim() === '' ? [] : ['sh', '-c', text]);

const isList = (value: unknown, item: (entry: unknown) => boolean) => Array.isArray(value) && value.every(item);
const isText = (value: unknown) => typeof value === 'string';
const isWhole = (value: unknown) => typeof value === 'number' && Number.isInteger(value) && value >= 0;
const isRecord = (value: unknown): value is Record<string, unknown> =>
    value !== null && typeof value === 'object' && !Array.isArray(value);

/**
 * JSON typed by hand, as a document the form can show: missing settings take the values
 * the server gives them, and a setting of the wrong kind is refused with the reason.
 * Fields the form doesn't know are kept for the server to judge.
 */
export function readDocument(value: unknown): RuleDocument | string {
    if (!isRecord(value)) return 'The rules must be one JSON object, in braces.';
    const document = {
        writable: null,
        protected: [],
        max_changed_files: null,
        checks: [],
        agents: [],
        models: [],
        data_class: null,
        budget_cents: null,
        requester_may_approve: null,
        ...value,
    } as RuleDocument;
    const paths = (entry: unknown) => isList(entry, isText);
    if (document.writable !== null && !paths(document.writable)) return '“writable” must be null or a list of paths.';
    for (const key of ['protected', 'agents', 'models'] as const) {
        if (!paths(document[key])) return `“${key}” must be a list of text.`;
    }
    if (document.sandboxes !== undefined && !paths(document.sandboxes)) return '“sandboxes” must be a list of text.';
    for (const key of ['max_changed_files', 'budget_cents'] as const) {
        if (document[key] !== null && !isWhole(document[key])) return `“${key}” must be null or a whole number.`;
    }
    if (document.data_class !== null && !isText(document.data_class)) return '“data_class” must be null or text.';
    if (document.requester_may_approve !== null && typeof document.requester_may_approve !== 'boolean') {
        return '“requester_may_approve” must be null, true or false.';
    }
    const isCheck = (entry: unknown) => isRecord(entry) && isText(entry.name) && paths(entry.command);
    if (!isList(document.checks, isCheck)) return 'Each check needs a “name” and a “command” list.';
    const isVariables = (entry: unknown) =>
        entry === undefined || (isRecord(entry) && Object.values(entry).every(isText));
    const isService = (entry: unknown) =>
        isRecord(entry) &&
        isText(entry.name) &&
        isText(entry.image) &&
        isWhole(entry.port) &&
        (entry.command === undefined || paths(entry.command)) &&
        isVariables(entry.env) &&
        isVariables(entry.connect);
    if (document.services !== undefined && !isList(document.services, isService)) {
        return 'Each service needs a “name”, an “image” and a “port”, and its variables must be text.';
    }
    if (document.agent_services != null && typeof document.agent_services !== 'boolean') {
        return '“agent_services” must be null, true or false.';
    }
    if (
        document.study != null &&
        !(isRecord(document.study) && isText(document.study.agent) && paths(document.study.command ?? []))
    ) {
        return '“study” needs an “agent”.';
    }
    if (document.own_computer != null && typeof document.own_computer !== 'boolean') {
        return '“own_computer” must be null, true or false.';
    }
    if (document.lessons != null && typeof document.lessons !== 'boolean') {
        return '“lessons” must be null, true or false.';
    }
    if (document.team_size != null && !isWhole(document.team_size)) {
        return '“team_size” must be null or a whole number.';
    }
    if (document.tests != null) {
        const tests = document.tests;
        if (!isRecord(tests)) return '“tests” must be null or an object.';
        if (tests.paths !== undefined && !paths(tests.paths)) return '“tests.paths” must be a list of paths.';
        if (tests.always != null && typeof tests.always !== 'boolean') return '“tests.always” must be true or false.';
    }
    if (document.challenger != null) {
        const challenger = document.challenger;
        if (!isRecord(challenger)) return '“challenger” must be null or an object.';
        if (!isWhole(challenger.share ?? 0)) return '“challenger.share” must be a whole number.';
        for (const key of ['agent', 'route'] as const) {
            if (challenger[key] !== undefined && !isText(challenger[key])) {
                return `“challenger.${key}” must be text.`;
            }
        }
    }
    if (document.automatic != null) {
        const automatic = document.automatic;
        if (!isRecord(automatic)) return '“automatic” must be null or an object.';
        for (const key of ['retry_checks', 'start_marked', 'follow_requests'] as const) {
            if (automatic[key] !== undefined && typeof automatic[key] !== 'boolean') {
                return `“automatic.${key}” must be true or false.`;
            }
        }
        if (automatic.label !== undefined && !isText(automatic.label)) return '“automatic.label” must be text.';
        if (automatic.at_once !== undefined && !isWhole(automatic.at_once)) {
            return '“automatic.at_once” must be a whole number.';
        }
    }
    if (document.request != null) {
        const request = document.request;
        if (!isRecord(request)) return '“request” must be null or an object.';
        if (request.open_as !== undefined && request.open_as !== 'ready' && request.open_as !== 'draft') {
            return '“request.open_as” must be “ready” or “draft”.';
        }
        if (request.checks !== undefined && !paths(request.checks)) {
            return '“request.checks” must be a list of names.';
        }
    }
    if (document.improvements != null) {
        if (!isRecord(document.improvements)) return '“improvements” must be null or an object.';
        for (const kind of ['tests', 'alerts', 'docs'] as const) {
            const named = document.improvements[kind];
            if (named !== undefined && !paths(named)) return `“improvements.${kind}” must be a list of paths.`;
        }
    }
    if (document.review != null) {
        if (!isRecord(document.review)) return '“review” must be null or an object.';
        const review = { ...emptyReview, ...document.review } as ReviewDocument;
        if (review.approvals !== null && !isWhole(review.approvals))
            return '“review.approvals” must be null or a whole number.';
        if (!paths(review.sensitive)) return '“review.sensitive” must be a list of paths.';
        const isRule = (entry: unknown) => isRecord(entry) && paths(entry.paths) && isWhole(entry.approvals ?? 1);
        if (!isList(review.require, isRule))
            return 'Each rule in “review.require” needs “paths” and whole-number “approvals”.';
        if (review.high_risk !== null && !(isRecord(review.high_risk) && isWhole(review.high_risk.approvals))) {
            return '“review.high_risk” must be null or have whole-number “approvals”.';
        }
        const isReviewer = (entry: unknown) =>
            isRecord(entry) &&
            isText(entry.name) &&
            isText(entry.agent) &&
            (entry.command === undefined || paths(entry.command)) &&
            isWhole(entry.approvals ?? 1);
        if (review.reviewers !== undefined && !isList(review.reviewers, isReviewer)) {
            return 'Each AI reviewer needs a “name” and an “agent”.';
        }
        if (
            review.guide != null &&
            !(isRecord(review.guide) && isText(review.guide.agent) && paths(review.guide.command ?? []))
        ) {
            return '“review.guide” needs an “agent”.';
        }
        if (
            review.security != null &&
            !(
                isRecord(review.security) &&
                isText(review.security.agent) &&
                paths(review.security.command ?? []) &&
                isWhole(review.security.approvals ?? 1)
            )
        ) {
            return '“review.security” needs an “agent”.';
        }
        if (review.attempts != null && !(isWhole(review.attempts) && review.attempts >= 1 && review.attempts <= 10)) {
            return '“review.attempts” must be null or a whole number from 1 to 10.';
        }
        document.review = {
            ...review,
            require: review.require.map((rule: Partial<PathReview>) => ({
                paths: [],
                approvals: 1,
                role: null,
                ...rule,
            })),
            reviewers: review.reviewers?.map((reviewer) => ({ ...reviewer, approvals: reviewer.approvals ?? 1 })),
        };
        if (document.review.reviewers === undefined) delete document.review.reviewers;
    }
    return document;
}

/** Mistakes the form can see before the server checks the whole document. */
export function problems(document: RuleDocument): string[] {
    const found: string[] = [];
    if (document.writable && document.writable.length === 0) {
        found.push('Where agents may work: add a path, or choose “Any file”.');
    }
    document.checks.forEach((check, index) => {
        const label = check.name || `check ${index + 1}`;
        if (nameProblem(check.name)) found.push(`Checks: give ${label} a name in lowercase letters and digits.`);
        if (check.command.length === 0) found.push(`Checks: give ${label} a command.`);
    });
    const services = document.services ?? [];
    services.forEach((service, index) => {
        const label = service.name || `service ${index + 1}`;
        if (serviceNameProblem(service.name)) found.push(`Services: give ${label} a name in lowercase letters.`);
        if (services.findIndex((other) => other.name === service.name) !== index) {
            found.push(`Services: two services are named ${label}.`);
        }
        if (imageProblem(service.image)) found.push(`Services: pin ${label}’s image by digest.`);
        if (!(service.port >= 1 && service.port <= 65535))
            found.push(`Services: give ${label} a port from 1 to 65535.`);
        if ((service.command ?? []).some((arg) => arg.includes(PASSWORD))) {
            found.push(`Services: ${label}’s command can’t hold ${PASSWORD}; give it in the service’s settings.`);
        }
        for (const name of [...Object.keys(service.env ?? {}), ...Object.keys(service.connect ?? {})]) {
            if (variableProblem(name)) found.push(`Services: ${label} sets ${name || 'a variable with no name'}.`);
        }
    });
    (document.review?.require ?? []).forEach((rule, index) => {
        if (rule.paths.length === 0) found.push(`Approvals: path rule ${index + 1} needs at least one path.`);
    });
    (document.review?.reviewers ?? []).forEach((reviewer, index) => {
        const label = reviewer.name || `reviewer ${index + 1}`;
        if (nameProblem(reviewer.name))
            found.push(`AI reviewers: give ${label} a name in lowercase letters and digits.`);
        if ((reviewer.agent === 'command' || reviewer.agent === 'acp') && (reviewer.command ?? []).length === 0) {
            found.push(`AI reviewers: ${label} needs a command to run.`);
        }
    });
    const guide = document.review?.guide;
    if (guide && (guide.agent === 'command' || guide.agent === 'acp') && (guide.command ?? []).length === 0) {
        found.push('Review guide: its agent needs a command to run.');
    }
    const security = document.review?.security;
    if (
        security &&
        (security.agent === 'command' || security.agent === 'acp') &&
        (security.command ?? []).length === 0
    ) {
        found.push('Security check: its agent needs a command to run.');
    }
    const study = document.study;
    if (study && (study.agent === 'command' || study.agent === 'acp') && (study.command ?? []).length === 0) {
        found.push('Structure studies: the agent needs a command to run.');
    }
    for (const name of document.request?.checks ?? []) {
        const problem = checkProblem(name);
        if (problem) found.push(`Pull requests: “${name}”. ${problem}`);
    }
    const label = document.automatic?.label;
    if (label !== undefined && !/^[\p{L}\p{N} ._:/-]{1,50}$/u.test(label.trim())) {
        found.push('By itself: a label has 1 to 50 letters, digits, spaces or - _ . : /.');
    }
    const atOnce = document.automatic?.at_once;
    if (atOnce !== undefined && (atOnce < 1 || atOnce > 10)) {
        found.push('By itself: between 1 and 10 changes may be under way at once.');
    }
    const challenger = document.challenger;
    if (challenger) {
        if (challenger.share > 100) found.push('Challenger: a challenger takes at most 100% of build runs.');
        if (challenger.share > 0 && !challenger.agent && !challenger.route) {
            found.push('Challenger: pick an agent, a model route or both.');
        }
    }
    if (document.improvements) {
        const improvements = document.improvements;
        const named = proposalKinds.filter((kind) => improvements[kind.key] !== undefined);
        if (named.length === 0) found.push('Proposals: turn on at least one kind of proposal, or turn them off.');
        for (const kind of named) {
            if ((improvements[kind.key] ?? []).length === 0) {
                found.push(`Proposals: give ${kind.noun} at least one path, or turn them off.`);
            }
        }
    }
    return found;
}

interface Props {
    document: RuleDocument;
    onChange: (document: RuleDocument) => void;
    options: RuleOptions;
    /** The protected paths that keep a test writer from the tests there are. */
    closedTests?: string[];
}

/** The same rules with the protected paths in `closed` as places for tests instead. */
export function openTests(document: RuleDocument, closed: string[]): RuleDocument {
    const moved = document.protected.filter((path) => closed.includes(path));
    if (moved.length === 0) return document;
    const paths = document.tests?.paths ?? [];
    return {
        ...document,
        protected: document.protected.filter((path) => !moved.includes(path)),
        tests: { ...document.tests, paths: [...paths, ...moved.filter((path) => !paths.includes(path))] },
    };
}

/** The kinds of proposals that what each service saw leads to. */
const leadsTo: Record<Source, (keyof ImprovementsDocument)[]> = {
    sentry: ['tests'],
    pagerduty: ['alerts', 'docs'],
    datadog: ['docs'],
};

/** Whether `wide` plainly holds everything at `path`. The server knows it for every pattern. */
const holds = (wide: string, path: string) =>
    wide === '**' || wide === path || (wide.endsWith('/**') && path.startsWith(wide.slice(0, -2)));

/**
 * The same rules asking for what `source` leads to, at the paths it already has or else the usual ones, and
 * with room for it there. What they protect stays protected, but for `closedTests`.
 */
export function askFor(document: RuleDocument, source: Source, closedTests: string[]): RuleDocument {
    // A regression test can't be written where nobody may write one.
    const opened = source === 'sentry' ? openTests(document, closedTests) : document;
    const tests = opened.tests?.paths ?? [];
    const improvements = { ...opened.improvements };
    for (const { key, suggestions } of proposalKinds.filter((kind) => leadsTo[source].includes(kind.key))) {
        const places = key === 'tests' ? tests : [];
        if (!improvements[key]?.length) improvements[key] = places.length > 0 ? places : suggestions.slice(0, 1);
    }
    const asked = { ...opened, improvements };
    const { writable } = opened;
    if (!writable) return asked;
    // Rules that name where agents may work keep them from everywhere else.
    const outside = leadsTo[source]
        .flatMap((key) => improvements[key] ?? [])
        .filter((path) => ![...writable, ...tests].some((wide) => holds(wide, path)));
    if (outside.length === 0) return asked;
    return source === 'sentry'
        ? { ...asked, tests: { ...opened.tests, paths: [...tests, ...outside] } }
        : { ...asked, writable: [...writable, ...outside] };
}

/** The protected paths that leave nobody a place for what `source` leads to. */
export function protectedFrom(document: RuleDocument, source: Source): string[] {
    const paths = leadsTo[source].flatMap((key) => document.improvements?.[key] ?? []);
    return document.protected.filter((wide) => paths.some((path) => holds(wide, path)));
}

type ChallengerChoice = 'none' | 'named' | 'off';

/** A share of build runs as one bar: the challenger's part, then the usual route's. */
function ShareBar({ share }: { share: number }) {
    return (
        <div className="mt-3">
            <div
                className="flex h-3 gap-0.5 overflow-hidden rounded-full bg-paper"
                role="img"
                aria-label={`${share}% of build runs go to the challenger, ${100 - share}% take the usual route`}
            >
                {share > 0 && <div className="h-full bg-live" style={{ width: `${share}%` }} />}
                {share < 100 && <div className="h-full flex-1 bg-sign" />}
            </div>
            <div className="mt-1 flex justify-between text-xs text-muted tabular-nums">
                <span className="flex items-center gap-1.5">
                    <span className="size-2 rounded-full bg-live" aria-hidden="true" />
                    Challenger {share}%
                </span>
                <span className="flex items-center gap-1.5">
                    Usual route {100 - share}%
                    <span className="size-2 rounded-full bg-sign" aria-hidden="true" />
                </span>
            </div>
        </div>
    );
}

function ChallengerSection({
    challenger,
    onChange,
    options,
}: {
    challenger: ChallengerDocument | null;
    onChange: (challenger: ChallengerDocument | null) => void;
    options: RuleOptions;
}) {
    const choice: ChallengerChoice =
        challenger === null
            ? 'none'
            : challenger.share === 0 && !challenger.agent && !challenger.route
              ? 'off'
              : 'named';
    const patch = (next: Partial<ChallengerDocument>) => {
        const merged: ChallengerDocument = { share: 10, ...challenger, ...next };
        if (!merged.agent) delete merged.agent;
        if (!merged.route) delete merged.route;
        onChange(merged);
    };
    return (
        <EditorSection
            id="challenger"
            icon="analyze"
            title="Challenger"
            description="Send a share of build runs to another agent, model route or both, so the scorecards can set it beside the usual route. Which changes go is a draw no one picks, and every attempt of a change stays on its side. The most specific level that names a challenger decides."
        >
            <Field label="At this level">
                <Segmented
                    label="Challenger at this level"
                    value={choice}
                    options={[
                        { value: 'none', label: 'Leave it to other levels' },
                        { value: 'named', label: 'Name a challenger' },
                        { value: 'off', label: 'No challenger here' },
                    ]}
                    onChange={(next) => {
                        if (next === 'none') onChange(null);
                        else if (next === 'off') onChange({ share: 0 });
                        else
                            onChange({
                                route: options.routes[0],
                                share: 10,
                            });
                    }}
                />
                {choice === 'off' && (
                    <p className="mt-2 text-sm text-muted">
                        Runs here take their usual route, even where a more general level names a challenger.
                    </p>
                )}
            </Field>
            {choice === 'named' && challenger && (
                <>
                    <Field
                        label="Agent"
                        htmlFor="challenger_agent"
                        hint="Every level must allow it, or the run takes its usual route."
                    >
                        <select
                            id="challenger_agent"
                            value={challenger.agent ?? ''}
                            onChange={(event) => patch({ agent: event.target.value || undefined })}
                            className={`${selectClass} w-full`}
                        >
                            <option value="">The agent the run asked for</option>
                            {sandboxed(options.agents).map((agent) => (
                                <option key={agent} value={agent}>
                                    {agentLabels[agent] ?? agent}
                                </option>
                            ))}
                        </select>
                    </Field>
                    <Field
                        label="Model route"
                        htmlFor="challenger_route"
                        hint="Its model and data class must be allowed, and its estimate within the budget."
                    >
                        <select
                            id="challenger_route"
                            value={challenger.route ?? ''}
                            onChange={(event) => patch({ route: event.target.value || undefined })}
                            className={`${selectClass} w-full`}
                        >
                            <option value="">The cheapest route allowed</option>
                            {options.routes.map((route) => (
                                <option key={route} value={route}>
                                    {route}
                                </option>
                            ))}
                        </select>
                    </Field>
                    <Field label="Share of build runs">
                        <div className="flex flex-wrap items-center gap-3">
                            <input
                                type="range"
                                min={1}
                                max={100}
                                value={challenger.share}
                                aria-label="Share of build runs, in percent"
                                onChange={(event) => patch({ share: Number(event.target.value) })}
                                className="w-full max-w-xs accent-[var(--color-live-deep)]"
                            />
                            <Stepper
                                label="Share of build runs"
                                value={challenger.share}
                                min={1}
                                max={100}
                                unit="%"
                                onChange={(share) => patch({ share })}
                            />
                        </div>
                        <ShareBar share={challenger.share} />
                    </Field>
                    <p className="my-4 flex items-start gap-2 rounded-lg bg-paper p-3 text-sm text-muted">
                        <Icon name="guard" className="mt-0.5 size-4 shrink-0 text-sign" />
                        Challenger runs go through the same gate, and their approvers see that a run is a challenger’s.
                        The scorecards only report: making it the usual route is a rule change to propose and approve.
                    </p>
                </>
            )}
        </EditorSection>
    );
}

function RequestSection({
    request,
    onChange,
    seen,
}: {
    request: RequestDocument | null;
    onChange: (request: RequestDocument | null) => void;
    seen: string[];
}) {
    const patch = (next: Partial<RequestDocument>) => {
        const merged: RequestDocument = { ...request, ...next };
        if (!merged.open_as) delete merged.open_as;
        if (!merged.checks?.length) delete merged.checks;
        onChange(Object.keys(merged).length === 0 ? null : merged);
    };
    return (
        <EditorSection
            id="request"
            icon="branch"
            title="Pull requests"
            description="What happens to an approved change on your code host, where CI and services such as Snyk, SonarQube or CodeQL check it too."
        >
            <Field
                label="Open as"
                hint="Some services skip drafts. When no level says, a change opens ready for someone who works alone, and as a draft in a team. Any level’s draft wins."
            >
                <Segmented
                    label="Open as"
                    value={request?.open_as ?? 'none'}
                    options={[
                        { value: 'none', label: 'Leave it to other levels' },
                        { value: 'ready', label: 'Ready for review' },
                        { value: 'draft', label: 'Draft' },
                    ]}
                    onChange={(value) => patch({ open_as: value === 'none' ? undefined : value })}
                />
            </Field>
            <Field
                label="Checks that must pass"
                htmlFor="request_checks"
                hint="Tollgate shows every check it finds. The ones named here must pass before Tollgate’s own check does, so your code host only has to require “tollgate”. Skipped is not passed. End a name with * to match its start."
            >
                <PathList
                    id="request_checks"
                    label="Checks that must pass"
                    value={request?.checks ?? []}
                    onChange={(checks) => patch({ checks })}
                    placeholder="Type a check’s name and press Enter"
                    suggestions={seen}
                    validate={checkProblem}
                />
            </Field>
        </EditorSection>
    );
}

type Says = 'none' | 'on' | 'off';

const says = (value: boolean | undefined): Says => (value === undefined ? 'none' : value ? 'on' : 'off');

function AutomaticSection({
    automatic,
    onChange,
}: {
    automatic: AutomaticDocument | null;
    onChange: (automatic: AutomaticDocument | null) => void;
}) {
    const current = automatic ?? {};
    const patch = (next: Partial<AutomaticDocument>) => {
        const merged: AutomaticDocument = { ...current, ...next };
        for (const key of Object.keys(merged) as (keyof AutomaticDocument)[]) {
            if (merged[key] === undefined) delete merged[key];
        }
        onChange(Object.keys(merged).length === 0 ? null : merged);
    };
    const choice = (key: 'retry_checks' | 'start_marked' | 'follow_requests', value: Says) =>
        patch({ [key]: value === 'none' ? undefined : value === 'on' });
    const options: { value: Says; label: string }[] = [
        { value: 'none', label: 'Leave it to other levels' },
        { value: 'on', label: 'On' },
        { value: 'off', label: 'Never' },
    ];
    return (
        <EditorSection
            id="automatic"
            icon="autopilot"
            title="By itself"
            description="Work Tollgate may start with nobody pressing start. Each is off unless some level turns it on, and any level can say never. Either way the change goes through the same gate, and a person approves it."
        >
            <Field
                label="Retry failed checks"
                hint="When a required check fails, the agent tries again from the same source, told what failed, within the attempts a change gets. A change that broke a scope rule never is."
            >
                <Segmented
                    label="Retry failed checks"
                    value={says(current.retry_checks)}
                    options={options}
                    onChange={(value) => choice('retry_checks', value)}
                />
            </Field>
            <Field
                label="Follow up on pull requests"
                hint="When a check fails on a delivered change's pull request, or your team comments on its code, the agent tries again, told so, within the attempts a change gets. Once approved, the change goes to the same pull request. Comments from outside the team, or hiding text, are left out."
            >
                <Segmented
                    label="Follow up on pull requests"
                    value={says(current.follow_requests)}
                    options={options}
                    onChange={(value) => choice('follow_requests', value)}
                />
            </Field>
            <Field
                label="Start marked tickets"
                hint="Open tickets with the label start as build runs, in the name of whoever switches it on for a project on the Autopilot page. Tickets written outside the team, or hiding text, wait for a person."
            >
                <Segmented
                    label="Start marked tickets"
                    value={says(current.start_marked)}
                    options={options}
                    onChange={(value) => choice('start_marked', value)}
                />
            </Field>
            {current.start_marked !== false && (
                <>
                    <Field
                        label="Label"
                        htmlFor="automatic_label"
                        hint="A ticket must carry every level's label. When no level names one, it is “tollgate”."
                    >
                        <input
                            id="automatic_label"
                            value={current.label ?? ''}
                            placeholder="tollgate"
                            onChange={(event) => patch({ label: event.target.value || undefined })}
                            className={`${inputClass} w-full max-w-xs`}
                        />
                    </Field>
                    <Field
                        label="Changes under way at once"
                        hint="Per project, the ones waiting for approval included. The fewest any level allows wins."
                    >
                        <Stepper
                            label="Changes under way at once"
                            value={current.at_once ?? 1}
                            min={1}
                            max={10}
                            onChange={(at_once) => patch({ at_once })}
                        />
                    </Field>
                </>
            )}
        </EditorSection>
    );
}

/** Picks an agent that only reads and explains, with its command where it needs one. */
function AgentThatReads({
    id,
    value,
    onChange,
    agents,
    commandLabel,
    placeholder,
}: {
    id: string;
    value: GuideSpec | undefined;
    onChange: (value: GuideSpec | undefined) => void;
    agents: string[];
    commandLabel: string;
    placeholder: string;
}) {
    return (
        <div className="space-y-2">
            <select
                id={id}
                value={value?.agent ?? ''}
                onChange={(event) => onChange(event.target.value ? { ...value, agent: event.target.value } : undefined)}
                className={selectClass}
            >
                <option value="">No agent from these rules</option>
                {sandboxed(agents).map((agent) => (
                    <option key={agent} value={agent}>
                        {agentLabels[agent] ?? agent}
                    </option>
                ))}
            </select>
            {value && (value.agent === 'command' || value.agent === 'acp') && (
                <input
                    aria-label={commandLabel}
                    value={commandText(value.command)}
                    onChange={(event) => onChange({ ...value, command: shellCommand(event.target.value) })}
                    placeholder={placeholder}
                    spellCheck={false}
                    className={`${inputClass} w-full max-w-md font-mono`}
                />
            )}
        </div>
    );
}

/** The most agents any rules may let share a task, as the trust core has it. */
const MOST_AGENTS = 8;

/** A few path patterns in a sentence. */
export function PathNames({ paths }: { paths: string[] }) {
    return paths.map((path, index) => (
        <span key={path}>
            {index > 0 && (index === paths.length - 1 ? ' and ' : ', ')}
            <code className="font-mono">{path}</code>
        </span>
    ));
}

/** How many agents may share a task, drawn as that many. */
function TeamSize({ value, onChange }: { value: number | null; onChange: (value: number | null) => void }) {
    const says =
        value === null
            ? 'Another level decides, or up to 4 may.'
            : value === 1
              ? 'One agent does each task. There are no teams.'
              : `Up to ${value} agents share a task.`;
    return (
        <div>
            <div className="flex flex-wrap items-center gap-2">
                <button
                    type="button"
                    aria-pressed={value === null}
                    onClick={() => onChange(null)}
                    className={`min-h-9 rounded-lg border px-3 text-sm ${
                        value === null ? 'border-sign bg-tint font-medium text-sign' : 'border-rule hover:border-sign'
                    }`}
                >
                    Leave to other levels
                </button>
                <div id="team_size" className="flex flex-wrap gap-1" role="group" aria-label="Agents on one task">
                    {Array.from({ length: MOST_AGENTS }, (_, index) => index + 1).map((count) => (
                        <button
                            key={count}
                            type="button"
                            aria-pressed={value === count}
                            aria-label={count === 1 ? 'One agent' : `${count} agents`}
                            onClick={() => onChange(count)}
                            className={`flex size-8 items-center justify-center rounded-lg border text-sm tabular-nums transition-colors ${
                                value !== null && count <= value
                                    ? 'border-sign bg-sign font-medium text-white'
                                    : 'border-rule hover:border-sign'
                            }`}
                        >
                            {count}
                        </button>
                    ))}
                </div>
            </div>
            <p className="mt-2 text-sm text-muted">{says}</p>
        </div>
    );
}

export default function RulesEditor({ document, onChange, options, closedTests = [] }: Props) {
    const set = (patch: Partial<RuleDocument>) => onChange({ ...document, ...patch });
    const setTests = (patch: Partial<TestsDocument>) => {
        const { paths = [], always } = { ...document.tests, ...patch };
        const next = { ...document };
        if (paths.length === 0 && !always) delete next.tests;
        else next.tests = { paths, ...(always && { always }) };
        onChange(next);
    };
    const closed = document.protected.filter((path) => closedTests.includes(path));
    const review = document.review ?? null;
    const setReview = (patch: Partial<ReviewDocument>) => {
        const next = { ...emptyReview, ...review, ...patch };
        set({ review: isEmptyReview(next) ? null : next });
    };

    const roleOptions = [
        { value: '', label: 'Anyone who approves changes' },
        ...options.approving_roles.map((role) => ({ value: role, label: `Only ${roleLabels[role]?.many ?? role}` })),
    ];

    return (
        <div className="space-y-6">
            <EditorSection
                id="scope"
                icon="guard"
                title="Where agents may work"
                description="Which files an agent may change. Levels below this one can narrow it, never widen it."
            >
                <Field label="Agents may change" hint="Protected paths stay off limits either way.">
                    <Segmented
                        label="Agents may change"
                        value={document.writable == null ? 'any' : 'some'}
                        options={[
                            { value: 'any', label: 'Any file' },
                            { value: 'some', label: 'Only some paths' },
                        ]}
                        onChange={(choice) => set({ writable: choice === 'any' ? null : (document.writable ?? []) })}
                    />
                    {document.writable != null && (
                        <div className="mt-3">
                            <PathList
                                label="Paths agents may change"
                                value={document.writable}
                                onChange={(writable) => set({ writable })}
                                placeholder="src/**"
                                suggestions={['src/**', 'tests/**', 'docs/**']}
                            />
                        </div>
                    )}
                </Field>
                <Field
                    label="Never change"
                    htmlFor="protected"
                    hint={
                        <>
                            <code className="font-mono">**</code> matches any folders,{' '}
                            <code className="font-mono">*</code> part of a name. A folder covers everything in it.
                        </>
                    }
                >
                    <PathList
                        id="protected"
                        value={document.protected}
                        onChange={(paths) => set({ protected: paths })}
                        placeholder=".github/**"
                        suggestions={['.github/**', 'tests/**', 'migrations/**', '**/*.lock']}
                    />
                </Field>
                <Field label="Files one change may touch" hint="A larger change is stopped before anyone reviews it.">
                    <div className="flex flex-wrap items-center gap-3">
                        <Segmented
                            label="Limit the files one change may touch"
                            value={document.max_changed_files == null ? 'none' : 'limit'}
                            options={[
                                { value: 'none', label: 'No limit here' },
                                { value: 'limit', label: 'Limit' },
                            ]}
                            onChange={(choice) =>
                                set({
                                    max_changed_files: choice === 'none' ? null : (document.max_changed_files ?? 30),
                                })
                            }
                        />
                        {document.max_changed_files != null && (
                            <Stepper
                                label="files per change"
                                value={document.max_changed_files}
                                min={1}
                                onChange={(max_changed_files) => set({ max_changed_files })}
                                unit="files"
                            />
                        )}
                    </div>
                </Field>
            </EditorSection>

            <EditorSection
                id="tests"
                icon="lock"
                title="Tests"
                description="An agent that writes both the code and its tests grades its own work. Say where the tests are, and only an agent that writes nothing else may change them."
            >
                {closed.length > 0 && (
                    <div className="py-4">
                        <div className="flex flex-wrap items-center gap-x-4 gap-y-3 rounded-xl border border-amber/60 bg-amber/10 p-3 text-sm">
                            <Pair on />
                            <p className="min-w-0 flex-1 basis-60">
                                <span className="font-medium">
                                    These rules keep every agent from <PathNames paths={closed} />, a test writer too.
                                </span>{' '}
                                <span className="text-muted">
                                    Let a test writer in, and whoever writes the code still can’t touch them.
                                </span>
                            </p>
                            <button
                                type="button"
                                onClick={() => onChange(openTests(document, closed))}
                                className="flex min-h-10 items-center gap-1.5 rounded-lg bg-sign px-4 py-2 font-medium text-white shadow-sm hover:bg-sign-deep"
                            >
                                <Icon name="lock" className="size-4" />
                                Let only a test writer in
                            </button>
                        </div>
                    </div>
                )}
                <Field
                    label="Where tests are"
                    htmlFor="test_places"
                    hint="No agent that writes code may change, add or delete anything here, in any run. With none, the usual places count, and only in runs with a test writer."
                >
                    <PathList
                        id="test_places"
                        value={document.tests?.paths ?? []}
                        onChange={(paths) => setTests({ paths })}
                        placeholder="tests/**"
                        suggestions={['tests/**', 'spec/**', '**/*.test.*', '**/*_test.*'].filter(
                            (path) => !document.protected.includes(path),
                        )}
                    />
                </Field>
                <Field
                    label="Another agent writes the tests"
                    hint="First one agent writes the tests from the task, then another the code. It costs a second agent. Any level that asks for it in every run gets it."
                >
                    <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
                        <Segmented
                            label="Another agent writes the tests"
                            value={document.tests?.always ? 'always' : 'asked'}
                            options={[
                                { value: 'asked', label: 'When asked' },
                                { value: 'always', label: 'In every run' },
                            ]}
                            onChange={(choice) => setTests({ always: choice === 'always' })}
                        />
                        <Pair on={document.tests?.always === true} />
                    </div>
                </Field>
            </EditorSection>

            <EditorSection
                id="checks"
                icon="check"
                title="Checks"
                description="Commands that must pass on the agent’s change, run again by Tollgate in a fresh sandbox. A run needs at least one check from some level."
            >
                <div className="py-4">
                    <Checks checks={document.checks} onChange={(checks) => set({ checks })} />
                </div>
                <div className="py-4">
                    <div className="mb-3">
                        <p className="text-sm font-medium">Services the checks need</p>
                        <p className="mt-1 text-xs leading-5 text-muted">
                            A database or cache, started fresh for each verification on a network of its own that
                            reaches nothing else, then removed. <code className="font-mono">{PASSWORD}</code> becomes a
                            password made for each run.
                        </p>
                    </div>
                    <Services
                        services={document.services ?? []}
                        onChange={(services) => {
                            const next: RuleDocument = { ...document, services };
                            if (services.length === 0) delete next.services;
                            onChange(next);
                        }}
                    />
                </div>
                <Field
                    label="Agents get their own copies"
                    hint="Started beside the agent, never shared with the checks. Any level that says never wins. If no level says, agents get none."
                >
                    <Segmented
                        label="Agents get their own copies of the services"
                        value={document.agent_services == null ? 'unset' : document.agent_services ? 'yes' : 'no'}
                        options={[
                            { value: 'unset', label: 'Leave to other levels' },
                            { value: 'yes', label: 'Allow' },
                            { value: 'no', label: 'Never' },
                        ]}
                        onChange={(choice) => {
                            const next = { ...document };
                            if (choice === 'unset') delete next.agent_services;
                            else next.agent_services = choice === 'yes';
                            onChange(next);
                        }}
                    />
                </Field>
            </EditorSection>

            <EditorSection
                id="approvals"
                icon="people"
                title="Approvals"
                description="Who must say yes before a change is delivered. Every level’s rules apply together, so a level can only ask for more."
            >
                <Field
                    label="The person who started a run may approve it"
                    hint="Any level that says never wins. If no level says, they may not."
                >
                    <Segmented
                        label="The person who started a run may approve it"
                        value={
                            document.requester_may_approve == null
                                ? 'unset'
                                : document.requester_may_approve
                                  ? 'yes'
                                  : 'no'
                        }
                        options={[
                            { value: 'unset', label: 'Leave to other levels' },
                            { value: 'yes', label: 'Allow' },
                            { value: 'no', label: 'Never' },
                        ]}
                        onChange={(choice) =>
                            set({ requester_may_approve: choice === 'unset' ? null : choice === 'yes' })
                        }
                    />
                </Field>
                <Field label="Approvals every change needs" hint="One when no level says.">
                    <div className="flex flex-wrap items-center gap-3">
                        <Segmented
                            label="Set the approvals every change needs"
                            value={review?.approvals == null ? 'unset' : 'set'}
                            options={[
                                { value: 'unset', label: 'Not set here' },
                                { value: 'set', label: 'Set' },
                            ]}
                            onChange={(choice) =>
                                setReview({ approvals: choice === 'unset' ? null : (review?.approvals ?? 2) })
                            }
                        />
                        {review?.approvals != null && (
                            <Stepper
                                label="approvals per change"
                                value={review.approvals}
                                min={1}
                                max={10}
                                onChange={(approvals) => setReview({ approvals })}
                                unit={review.approvals === 1 ? 'person' : 'people'}
                            />
                        )}
                    </div>
                </Field>
                <Field
                    label="Attempts per change"
                    hint="How many times an agent may try, the first included, when people send its change back with notes. Three when no level says; the fewest any level allows wins."
                >
                    <div className="flex flex-wrap items-center gap-3">
                        <Segmented
                            label="Set the attempts per change"
                            value={review?.attempts == null ? 'unset' : 'set'}
                            options={[
                                { value: 'unset', label: 'Not set here' },
                                { value: 'set', label: 'Set' },
                            ]}
                            onChange={(choice) =>
                                setReview({ attempts: choice === 'unset' ? undefined : (review?.attempts ?? 3) })
                            }
                        />
                        {review?.attempts != null && (
                            <Stepper
                                label="attempts per change"
                                value={review.attempts}
                                min={1}
                                max={10}
                                onChange={(attempts) => setReview({ attempts })}
                                unit={review.attempts === 1 ? 'attempt' : 'attempts'}
                            />
                        )}
                    </div>
                </Field>
                <Field
                    label="Sensitive paths"
                    htmlFor="sensitive"
                    hint="A change that touches these scores higher on risk."
                >
                    <PathList
                        id="sensitive"
                        value={review?.sensitive ?? []}
                        onChange={(sensitive) => setReview({ sensitive })}
                        placeholder="src/auth/**"
                        suggestions={['src/auth/**', 'migrations/**', 'infra/**']}
                    />
                </Field>
                <Field
                    label="Paths that need more"
                    hint="More approvals, or approvals from a role, for changes to some paths."
                >
                    <PathRules
                        rules={review?.require ?? []}
                        onChange={(require) => setReview({ require })}
                        roleOptions={roleOptions}
                    />
                </Field>
                <Field
                    label="Risky changes"
                    hint="Each change gets a risk score from 0 to 100, explained on its run page."
                >
                    <Switch
                        checked={review?.high_risk != null}
                        onChange={(on) =>
                            setReview({ high_risk: on ? { score: null, approvals: 2, role: null } : null })
                        }
                        label="Ask more of risky changes"
                    />
                    {review?.high_risk && (
                        <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg bg-paper p-3 text-sm">
                            <span>A score of</span>
                            <Stepper
                                label="risk score threshold"
                                value={review.high_risk.score ?? 50}
                                min={1}
                                max={100}
                                onChange={(score) => setReview({ high_risk: { ...review.high_risk!, score } })}
                            />
                            <span>or more needs</span>
                            <Stepper
                                label="approvals for risky changes"
                                value={review.high_risk.approvals}
                                min={1}
                                max={10}
                                onChange={(approvals) => setReview({ high_risk: { ...review.high_risk!, approvals } })}
                            />
                            <span>approvals from</span>
                            <select
                                aria-label="Who approves risky changes"
                                value={review.high_risk.role ?? ''}
                                onChange={(event) =>
                                    setReview({ high_risk: { ...review.high_risk!, role: event.target.value || null } })
                                }
                                className={selectClass}
                            >
                                {roleOptions.map((option) => (
                                    <option key={option.value} value={option.value}>
                                        {option.value ? roleLabels[option.value]?.many : 'anyone who approves'}
                                    </option>
                                ))}
                            </select>
                        </div>
                    )}
                </Field>
                <Field
                    label="AI reviewers"
                    hint="An agent reads every verified change. Its findings can only add to what the change needs, never approve it."
                >
                    <Reviewers
                        reviewers={review?.reviewers ?? []}
                        onChange={(reviewers) => setReview({ reviewers })}
                        options={options}
                        roleOptions={roleOptions}
                    />
                </Field>
                <Field
                    label="Security check"
                    htmlFor="review_security"
                    hint="When a change is about login, payments, customer data or another security list, an agent goes through that list. A point it leaves open asks for the approvals you pick here, and whoever approves has to look at it."
                >
                    <AgentThatReads
                        id="review_security"
                        value={review?.security}
                        onChange={(named) =>
                            setReview({
                                security: named && {
                                    approvals:
                                        review?.security?.approvals ??
                                        (document.requester_may_approve === false ? 2 : 1),
                                    role: review?.security?.role ?? null,
                                    ...named,
                                },
                            })
                        }
                        agents={options.agents}
                        commandLabel="The command that checks the security"
                        placeholder="check-security"
                    />
                    {review?.security && (
                        <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg bg-paper p-3 text-sm">
                            <span>An open point needs</span>
                            <Stepper
                                label="approvals for an open security point"
                                value={review.security.approvals}
                                min={1}
                                max={10}
                                onChange={(approvals) => setReview({ security: { ...review.security!, approvals } })}
                            />
                            <span>approvals from</span>
                            <select
                                aria-label="Who approves open security points"
                                value={review.security.role ?? ''}
                                onChange={(event) =>
                                    setReview({ security: { ...review.security!, role: event.target.value || null } })
                                }
                                className={selectClass}
                            >
                                {roleOptions.map((option) => (
                                    <option key={option.value} value={option.value}>
                                        {option.value ? roleLabels[option.value]?.many : 'anyone who approves'}
                                    </option>
                                ))}
                            </select>
                        </div>
                    )}
                    {review?.security && (
                        <p className="mt-2 text-xs text-muted">
                            {review.security.approvals > 1
                                ? 'So more than one person decides about an open point. Without that many, nobody can approve such a change.'
                                : 'One is what any change needs anyway: whoever approves still has to tick each open point. Pick 2 to have a second person look.'}
                        </p>
                    )}
                </Field>
                <Field
                    label="Review guide"
                    htmlFor="review_guide"
                    hint="An agent explains each change on its page: what happens before and now, and what it does to speed. It only explains. With Claude Code on your computer, Tollgate offers a guide without this."
                >
                    <AgentThatReads
                        id="review_guide"
                        value={review?.guide}
                        onChange={(guide) => setReview({ guide })}
                        agents={options.agents}
                        commandLabel="The command that writes the guide"
                        placeholder="explain-change"
                    />
                </Field>
            </EditorSection>

            <EditorSection
                id="agents"
                icon="models"
                title="Agents and models"
                description="Which agents and models runs may use, and where they run. Leave a choice empty to leave it to other levels."
            >
                <Field label="Agents" hint="None picked: any agent, unless another level limits them.">
                    <PillGroup
                        label="Agents"
                        value={document.agents}
                        options={options.agents.map((agent) => ({ value: agent, label: agentLabels[agent] ?? agent }))}
                        onChange={(agents) => set({ agents })}
                    />
                </Field>
                <Field label="Models" htmlFor="models" hint="Model names as the organization’s model routes give them.">
                    <PathList
                        id="models"
                        value={document.models}
                        onChange={(models) => set({ models })}
                        placeholder={options.models[0] ?? 'Any model'}
                        suggestions={options.models}
                        validate={() => null}
                    />
                </Field>
                <Field label="Sandboxes" hint="None picked: any sandbox the run’s worker offers.">
                    <PillGroup
                        label="Sandboxes"
                        value={document.sandboxes ?? []}
                        options={options.sandboxes.map((sandbox) => ({
                            value: sandbox,
                            label: sandboxLabels[sandbox] ?? sandbox,
                        }))}
                        onChange={(sandboxes) => set({ sandboxes })}
                    />
                </Field>
                <Field
                    label="Claude Code on people’s own computers"
                    hint="On their own Claude plan, outside Tollgate’s sandbox. The change is checked and approved as usual. Nobody may unless a level allows it. Never wins, and a level that limits sandboxes or models must allow it too."
                >
                    <Segmented
                        label="Claude Code on people’s own computers"
                        value={document.own_computer == null ? 'unset' : document.own_computer ? 'yes' : 'no'}
                        options={[
                            { value: 'unset', label: 'Leave to other levels' },
                            { value: 'yes', label: 'Allow' },
                            { value: 'no', label: 'Never' },
                        ]}
                        onChange={(choice) => {
                            const next = { ...document };
                            if (choice === 'unset') delete next.own_computer;
                            else next.own_computer = choice === 'yes';
                            onChange(next);
                        }}
                    />
                </Field>
                <Field
                    label="Lessons from earlier runs"
                    hint="Agents say what they learned, and later agents on the project are told what a person kept. On unless a level turns it off. Lessons are advice: they change no rule and no check."
                >
                    <Segmented
                        label="Lessons from earlier runs"
                        value={document.lessons == null ? 'unset' : document.lessons ? 'yes' : 'no'}
                        options={[
                            { value: 'unset', label: 'Leave to other levels' },
                            { value: 'yes', label: 'Pass on' },
                            { value: 'no', label: 'Off' },
                        ]}
                        onChange={(choice) => {
                            const next = { ...document };
                            if (choice === 'unset') delete next.lessons;
                            else next.lessons = choice === 'yes';
                            onChange(next);
                        }}
                    />
                </Field>
                <Field
                    label="Agents on one task"
                    htmlFor="team_size"
                    hint="How many may share a task as a team. The change they make together is checked and approved like any other. The lowest number any level names wins, and 4 may when none does."
                >
                    <TeamSize
                        value={document.team_size ?? null}
                        onChange={(team_size) => {
                            const next: RuleDocument = { ...document, team_size };
                            if (team_size === null) delete next.team_size;
                            onChange(next);
                        }}
                    />
                </Field>
                <Field
                    label="Agent that reads whole projects"
                    htmlFor="study"
                    hint="It studies how projects are built for the Structure page and goes through the security lists for the Security page, in the sandbox. It can only read, and people start each change it suggests."
                >
                    <AgentThatReads
                        id="study"
                        value={document.study ?? undefined}
                        onChange={(study) => {
                            const next = { ...document, study };
                            if (!study) delete next.study;
                            onChange(next);
                        }}
                        agents={options.agents}
                        commandLabel="The command that studies projects"
                        placeholder="study-projects"
                    />
                </Field>
                <Field
                    label="Most sensitive code"
                    hint="Runs are refused on a project whose code is more sensitive than this."
                >
                    <Segmented
                        label="Most sensitive code"
                        value={document.data_class ?? ''}
                        options={[
                            { value: '', label: 'Not set' },
                            ...options.data_classes.map((data_class) => ({
                                value: data_class,
                                label: dataClassLabels[data_class]?.label ?? data_class,
                            })),
                        ]}
                        onChange={(data_class) => set({ data_class: data_class || null })}
                    />
                    {document.data_class && dataClassLabels[document.data_class] && (
                        <p className="mt-2 text-sm text-muted">{dataClassLabels[document.data_class].meaning}</p>
                    )}
                </Field>
            </EditorSection>

            <ChallengerSection
                challenger={document.challenger ?? null}
                onChange={(challenger) => set({ challenger })}
                options={options}
            />

            <AutomaticSection automatic={document.automatic ?? null} onChange={(automatic) => set({ automatic })} />
            <RequestSection
                request={document.request ?? null}
                onChange={(request) => set({ request })}
                seen={options.outside_checks}
            />

            <EditorSection
                id="budget"
                icon="cost"
                title="Budget"
                description="What one run may spend on models. Runs hold this amount before they start."
            >
                <Field label="Most one run may spend">
                    <div className="flex flex-wrap items-center gap-3">
                        <Segmented
                            label="Limit spending per run"
                            value={document.budget_cents == null ? 'none' : 'limit'}
                            options={[
                                { value: 'none', label: 'No limit here' },
                                { value: 'limit', label: 'Limit' },
                            ]}
                            onChange={(choice) =>
                                set({ budget_cents: choice === 'none' ? null : (document.budget_cents ?? 500) })
                            }
                        />
                        {document.budget_cents != null && (
                            <Money cents={document.budget_cents} onChange={(budget_cents) => set({ budget_cents })} />
                        )}
                    </div>
                </Field>
            </EditorSection>

            <EditorSection
                id="proposals"
                icon="proposals"
                title="Proposals from production"
                description="Tollgate can read what production went through and propose a fix for next time: a regression test, an alert or a runbook. A person reads every proposal before it runs."
            >
                {proposalKinds.map((kind) => {
                    const named = document.improvements?.[kind.key];
                    const setKind = (value: string[] | undefined) => {
                        const next: ImprovementsDocument = { ...document.improvements, [kind.key]: value };
                        if (value === undefined) delete next[kind.key];
                        set({ improvements: Object.keys(next).length === 0 ? null : next });
                    };
                    return (
                        <div key={kind.key} className="border-b border-rule/60 py-4 last:border-0">
                            <Switch
                                checked={named !== undefined}
                                onChange={(on) => setKind(on ? kind.suggestions.slice(0, 1) : undefined)}
                                label={kind.label}
                                description={kind.description}
                            />
                            {named !== undefined && (
                                <div className="mt-4 md:pl-12">
                                    <p className="mb-1 text-sm font-medium">{kind.where}</p>
                                    <p className="mb-2 text-xs text-muted">
                                        A proposal may change only these paths, where every level allows it. Protected
                                        paths stay protected.
                                    </p>
                                    <PathList
                                        label={`Paths ${kind.noun} may write`}
                                        value={named}
                                        onChange={setKind}
                                        placeholder={kind.suggestions[0]}
                                        suggestions={kind.suggestions}
                                    />
                                </div>
                            )}
                        </div>
                    );
                })}
                <p className="pb-4 text-xs text-muted">
                    Connect Sentry, PagerDuty or Datadog on the{' '}
                    <Link href="/integrations" className="text-sign hover:underline">
                        integrations page
                    </Link>
                    , and choose on each{' '}
                    <Link href="/projects" className="text-sign hover:underline">
                        project’s page
                    </Link>{' '}
                    what it hears from.
                </p>
            </EditorSection>
        </div>
    );
}

function RowCard({
    children,
    onRemove,
    removeLabel,
}: {
    children: ReactNode;
    onRemove: () => void;
    removeLabel: string;
}) {
    return (
        <div className="relative rounded-lg border border-rule bg-paper/50 p-3 pr-11">
            {children}
            <button
                type="button"
                aria-label={removeLabel}
                onClick={onRemove}
                className="absolute top-2 right-2 rounded-md px-2 py-1 text-muted hover:bg-stop/10 hover:text-stop"
            >
                ×
            </button>
        </div>
    );
}

function AddButton({ onClick, children }: { onClick: () => void; children: ReactNode }) {
    return (
        <button
            type="button"
            onClick={onClick}
            className="rounded-lg border border-dashed border-rule px-3 py-1.5 text-sm text-sign hover:border-sign hover:bg-sign/5"
        >
            + {children}
        </button>
    );
}

function Checks({ checks, onChange }: { checks: CheckSpec[]; onChange: (checks: CheckSpec[]) => void }) {
    const update = (index: number, patch: Partial<CheckSpec>) =>
        onChange(checks.map((check, i) => (i === index ? { ...check, ...patch } : check)));

    return (
        <div className="space-y-3">
            {checks.length === 0 && (
                <p className="rounded-lg border border-dashed border-rule px-4 py-5 text-center text-sm text-muted">
                    No checks at this level yet.
                </p>
            )}
            {checks.map((check, index) => {
                const problem = check.name ? nameProblem(check.name) : null;
                return (
                    <RowCard
                        key={index}
                        onRemove={() => onChange(checks.filter((_, i) => i !== index))}
                        removeLabel={`Remove check ${check.name || index + 1}`}
                    >
                        <div className="grid gap-3 sm:grid-cols-[12rem_1fr]">
                            <label className="block text-xs text-muted">
                                Name
                                <input
                                    value={check.name}
                                    onChange={(event) => update(index, { name: event.target.value })}
                                    placeholder="tests"
                                    spellCheck={false}
                                    autoCapitalize="off"
                                    className={`${inputClass} mt-1 font-mono ${problem ? 'border-stop' : ''}`}
                                />
                            </label>
                            <label className="block text-xs text-muted">
                                Command
                                <input
                                    value={commandText(check.command)}
                                    onChange={(event) => update(index, { command: shellCommand(event.target.value) })}
                                    placeholder="make test"
                                    spellCheck={false}
                                    autoCapitalize="off"
                                    className={`${inputClass} mt-1 font-mono`}
                                />
                            </label>
                        </div>
                        {problem && <p className="mt-1 text-xs text-stop">{problem}</p>}
                    </RowCard>
                );
            })}
            <AddButton onClick={() => onChange([...checks, { name: checks.length === 0 ? 'tests' : '', command: [] }])}>
                Add a check
            </AddButton>
        </div>
    );
}

function Services({ services, onChange }: { services: ServiceSpec[]; onChange: (services: ServiceSpec[]) => void }) {
    const update = (index: number, patch: Partial<ServiceSpec>) =>
        onChange(services.map((service, i) => (i === index ? { ...service, ...patch } : service)));
    const named = new Set(services.map((service) => service.name));
    const presets = servicePresets.filter((preset) => !named.has(preset.service.name));

    return (
        <div className="space-y-3">
            {services.length === 0 && (
                <p className="rounded-lg border border-dashed border-rule px-4 py-5 text-center text-sm text-muted">
                    No services at this level. Add one when a check needs a database or a cache.
                </p>
            )}
            {services.map((service, index) => {
                const nameIssue = service.name ? serviceNameProblem(service.name) : null;
                const imageIssue = service.image ? imageProblem(service.image) : null;
                const logo = serviceLogo(service.image);
                return (
                    <RowCard
                        key={index}
                        onRemove={() => onChange(services.filter((_, i) => i !== index))}
                        removeLabel={`Remove service ${service.name || index + 1}`}
                    >
                        <div className="flex items-start gap-3">
                            <span className="hidden sm:contents">
                                {logo ? (
                                    <Logo service={logo} name={service.name} />
                                ) : (
                                    <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-rule bg-white text-sign">
                                        <Icon name="integrations" className="size-5" />
                                    </span>
                                )}
                            </span>
                            <div className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_5rem] gap-3 sm:grid-cols-[minmax(0,16rem)_7rem]">
                                <label className="block text-xs text-muted">
                                    Name
                                    <input
                                        value={service.name}
                                        onChange={(event) => update(index, { name: event.target.value })}
                                        placeholder="postgres"
                                        spellCheck={false}
                                        autoCapitalize="off"
                                        className={`${inputClass} mt-1 font-mono ${nameIssue ? 'border-stop' : ''}`}
                                    />
                                </label>
                                <label className="block text-xs text-muted">
                                    Port
                                    <input
                                        type="number"
                                        inputMode="numeric"
                                        min={1}
                                        max={65535}
                                        value={service.port || ''}
                                        onChange={(event) =>
                                            update(index, { port: Number.parseInt(event.target.value, 10) || 0 })
                                        }
                                        placeholder="5432"
                                        className={`${inputClass} mt-1 font-mono tabular-nums`}
                                    />
                                </label>
                            </div>
                        </div>
                        {nameIssue && <p className="mt-1 text-xs text-stop">{nameIssue}</p>}
                        <label className="mt-3 block text-xs text-muted">
                            Image, pinned by digest
                            <input
                                value={service.image}
                                onChange={(event) => update(index, { image: event.target.value.trim() })}
                                placeholder="postgres@sha256:…"
                                spellCheck={false}
                                autoCapitalize="off"
                                className={`${inputClass} mt-1 font-mono text-xs ${imageIssue ? 'border-stop' : ''}`}
                            />
                        </label>
                        {imageIssue && <p className="mt-1 text-xs text-stop">{imageIssue}</p>}
                        <div className="mt-3 grid gap-3 xl:grid-cols-2">
                            <Variables
                                title="The service’s settings"
                                label={`Settings for ${service.name || `service ${index + 1}`}`}
                                value={service.env ?? {}}
                                onChange={(env) => update(index, { env })}
                                placeholder={['POSTGRES_PASSWORD', PASSWORD]}
                            />
                            <Variables
                                title="What checks get"
                                label={`What checks get from ${service.name || `service ${index + 1}`}`}
                                value={service.connect ?? {}}
                                onChange={(connect) => update(index, { connect })}
                                placeholder={['DATABASE_URL', `postgres://app:${PASSWORD}@postgres/app`]}
                            />
                        </div>
                        <details className="mt-3 text-sm" open={(service.command ?? []).length > 0}>
                            <summary className="cursor-pointer text-xs text-muted">
                                Command (the image’s own when empty)
                            </summary>
                            <input
                                aria-label={`Command for ${service.name || `service ${index + 1}`}`}
                                value={commandText(service.command)}
                                onChange={(event) => {
                                    const command =
                                        event.target.value.trim() === '' ? [] : event.target.value.trim().split(/\s+/);
                                    update(index, { command });
                                }}
                                placeholder="postgres -c fsync=off"
                                spellCheck={false}
                                className={`${inputClass} mt-2 font-mono`}
                            />
                        </details>
                        <ul className="mt-3 flex flex-wrap gap-2 text-xs text-muted">
                            <li className="inline-flex items-center gap-1 rounded-full bg-tint px-2 py-0.5 text-sign">
                                <Icon name="arrow" className="size-3.5" />
                                checks reach{' '}
                                <code className="font-mono">
                                    {service.name || 'it'}:{service.port || '…'}
                                </code>
                            </li>
                            <li className="inline-flex items-center gap-1 rounded-full bg-tint px-2 py-0.5 text-sign">
                                <Icon name="blocked" className="size-3.5" /> no internet, no host
                            </li>
                            <li className="inline-flex items-center gap-1 rounded-full bg-tint px-2 py-0.5 text-sign">
                                <Icon name="key" className="size-3.5" /> a new password each run
                            </li>
                        </ul>
                    </RowCard>
                );
            })}
            <div className="flex flex-wrap gap-2">
                {presets.map((preset) => (
                    <button
                        key={preset.logo}
                        type="button"
                        onClick={() => onChange([...services, structuredClone(preset.service)])}
                        className="inline-flex items-center gap-2 rounded-lg border border-dashed border-rule py-1.5 pr-3 pl-2 text-sm text-sign hover:border-sign hover:bg-sign/5"
                    >
                        <Logo service={preset.logo} name={preset.label} size="size-5" bare />
                        Add {preset.label} <span className="text-xs text-muted">{preset.version}</span>
                    </button>
                ))}
                <AddButton onClick={() => onChange([...services, { name: '', image: '', port: 0 }])}>
                    Another service
                </AddButton>
            </div>
        </div>
    );
}

/** Variables as rows of name and value. */
function Variables({
    title,
    label,
    value,
    onChange,
    placeholder,
}: {
    title: string;
    label: string;
    value: Record<string, string>;
    onChange: (value: Record<string, string>) => void;
    placeholder: [string, string];
}) {
    const rows = Object.entries(value);
    const write = (next: [string, string][]) => onChange(Object.fromEntries(next));
    return (
        <fieldset className="min-w-0 rounded-lg border border-rule bg-white p-2.5 sm:p-3">
            <legend className="px-1 text-xs font-medium text-ink">{title}</legend>
            <div className="space-y-2">
                {rows.map(([name, text], index) => {
                    const problem = name ? variableProblem(name) : null;
                    return (
                        <div key={index}>
                            <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-1.5 gap-y-1 sm:grid-cols-[minmax(0,2fr)_auto_minmax(0,3fr)_auto]">
                                <input
                                    aria-label={`${label}: name ${index + 1}`}
                                    value={name}
                                    onChange={(event) =>
                                        write(rows.map((row, i) => (i === index ? [event.target.value, row[1]] : row)))
                                    }
                                    placeholder={placeholder[0]}
                                    spellCheck={false}
                                    autoCapitalize="off"
                                    className={`${inputClass} col-start-1 row-start-1 font-mono text-xs ${problem ? 'border-stop' : ''}`}
                                />
                                <span className="hidden text-muted sm:col-start-2 sm:row-start-1 sm:block">=</span>
                                <input
                                    aria-label={`${label}: value ${index + 1}`}
                                    value={text}
                                    onChange={(event) =>
                                        write(rows.map((row, i) => (i === index ? [row[0], event.target.value] : row)))
                                    }
                                    placeholder={placeholder[1]}
                                    spellCheck={false}
                                    autoCapitalize="off"
                                    className={`${inputClass} col-start-1 row-start-2 font-mono text-xs sm:col-start-3 sm:row-start-1`}
                                />
                                <button
                                    type="button"
                                    aria-label={`${label}: remove ${name || index + 1}`}
                                    onClick={() => write(rows.filter((_, i) => i !== index))}
                                    className="col-start-2 row-span-2 row-start-1 rounded-md px-1.5 py-1 text-muted hover:bg-stop/10 hover:text-stop sm:col-start-4 sm:row-span-1"
                                >
                                    ×
                                </button>
                            </div>
                            {problem && <p className="mt-1 text-xs text-stop">{problem}</p>}
                        </div>
                    );
                })}
                <button
                    type="button"
                    onClick={() => write([...rows, ['', '']])}
                    disabled={'' in value}
                    className="text-xs text-sign hover:underline disabled:text-muted disabled:no-underline"
                >
                    + Add a variable
                </button>
            </div>
        </fieldset>
    );
}

function PathRules({
    rules,
    onChange,
    roleOptions,
}: {
    rules: PathReview[];
    onChange: (rules: PathReview[]) => void;
    roleOptions: { value: string; label: string }[];
}) {
    const update = (index: number, patch: Partial<PathReview>) =>
        onChange(rules.map((rule, i) => (i === index ? { ...rule, ...patch } : rule)));

    return (
        <div className="space-y-3">
            {rules.map((rule, index) => (
                <RowCard
                    key={index}
                    onRemove={() => onChange(rules.filter((_, i) => i !== index))}
                    removeLabel={`Remove path rule ${index + 1}`}
                >
                    <PathList
                        label={`Paths for rule ${index + 1}`}
                        value={rule.paths}
                        onChange={(paths) => update(index, { paths })}
                        placeholder="migrations/**"
                    />
                    <div className="mt-3 flex flex-wrap items-center gap-3 text-sm">
                        <span>need</span>
                        <Stepper
                            label={`approvals for rule ${index + 1}`}
                            value={rule.approvals}
                            min={1}
                            max={10}
                            onChange={(approvals) => update(index, { approvals })}
                            unit={rule.approvals === 1 ? 'approval' : 'approvals'}
                        />
                        <select
                            aria-label={`Who approves rule ${index + 1}`}
                            value={rule.role ?? ''}
                            onChange={(event) => update(index, { role: event.target.value || null })}
                            className={selectClass}
                        >
                            {roleOptions.map((option) => (
                                <option key={option.value} value={option.value}>
                                    {option.value
                                        ? `from ${roleLabels[option.value]?.many}`
                                        : 'from anyone who approves'}
                                </option>
                            ))}
                        </select>
                    </div>
                </RowCard>
            ))}
            <AddButton onClick={() => onChange([...rules, { paths: [], approvals: 2, role: null }])}>
                Add a path rule
            </AddButton>
        </div>
    );
}

function Reviewers({
    reviewers,
    onChange,
    options,
    roleOptions,
}: {
    reviewers: ReviewerSpec[];
    onChange: (reviewers: ReviewerSpec[]) => void;
    options: RuleOptions;
    roleOptions: { value: string; label: string }[];
}) {
    const update = (index: number, patch: Partial<ReviewerSpec>) =>
        onChange(reviewers.map((reviewer, i) => (i === index ? { ...reviewer, ...patch } : reviewer)));

    return (
        <div className="space-y-3">
            {reviewers.map((reviewer, index) => {
                const problem = reviewer.name ? nameProblem(reviewer.name) : null;
                const needsCommand = reviewer.agent === 'command' || reviewer.agent === 'acp';
                return (
                    <RowCard
                        key={index}
                        onRemove={() => onChange(reviewers.filter((_, i) => i !== index))}
                        removeLabel={`Remove reviewer ${reviewer.name || index + 1}`}
                    >
                        <div className="grid gap-3 sm:grid-cols-2">
                            <label className="block text-xs text-muted">
                                Name
                                <input
                                    value={reviewer.name}
                                    onChange={(event) => update(index, { name: event.target.value })}
                                    placeholder="security"
                                    spellCheck={false}
                                    autoCapitalize="off"
                                    className={`${inputClass} mt-1 font-mono ${problem ? 'border-stop' : ''}`}
                                />
                            </label>
                            <label className="block text-xs text-muted">
                                Agent
                                <select
                                    value={reviewer.agent}
                                    onChange={(event) => update(index, { agent: event.target.value })}
                                    className={`${selectClass} mt-1 w-full`}
                                >
                                    {sandboxed(options.agents).map((agent) => (
                                        <option key={agent} value={agent}>
                                            {agentLabels[agent] ?? agent}
                                        </option>
                                    ))}
                                </select>
                            </label>
                        </div>
                        {problem && <p className="mt-1 text-xs text-stop">{problem}</p>}
                        <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-2 text-sm">
                            <span>A finding at</span>
                            <select
                                aria-label={`Finding level for reviewer ${reviewer.name || index + 1}`}
                                value={reviewer.on ?? 'high'}
                                onChange={(event) =>
                                    update(index, { on: event.target.value === 'high' ? null : event.target.value })
                                }
                                className={selectClass}
                            >
                                {options.severities.map((severity) => (
                                    <option key={severity} value={severity}>
                                        {severity}
                                    </option>
                                ))}
                            </select>
                            <span>or worse needs</span>
                            <Stepper
                                label={`approvals for reviewer ${reviewer.name || index + 1}`}
                                value={reviewer.approvals}
                                min={1}
                                max={10}
                                onChange={(approvals) => update(index, { approvals })}
                            />
                            <select
                                aria-label={`Who approves after reviewer ${reviewer.name || index + 1}`}
                                value={reviewer.role ?? ''}
                                onChange={(event) => update(index, { role: event.target.value || null })}
                                className={selectClass}
                            >
                                {roleOptions.map((option) => (
                                    <option key={option.value} value={option.value}>
                                        {option.value
                                            ? `approvals from ${roleLabels[option.value]?.many}`
                                            : 'approvals from anyone'}
                                    </option>
                                ))}
                            </select>
                        </div>
                        <details className="mt-3 text-sm" open={needsCommand || Boolean(reviewer.image)}>
                            <summary className="cursor-pointer text-xs text-muted">Image and command</summary>
                            <div className="mt-2 grid gap-3 sm:grid-cols-2">
                                <label className="block text-xs text-muted">
                                    Image, pinned by digest (the project’s when empty)
                                    <input
                                        value={reviewer.image ?? ''}
                                        onChange={(event) =>
                                            update(index, { image: event.target.value.trim() || null })
                                        }
                                        placeholder="ghcr.io/org/reviewer@sha256:…"
                                        spellCheck={false}
                                        className={`${inputClass} mt-1 font-mono`}
                                    />
                                </label>
                                <label className="block text-xs text-muted">
                                    Command{needsCommand ? '' : ' (optional)'}
                                    <input
                                        value={commandText(reviewer.command)}
                                        onChange={(event) =>
                                            update(index, { command: shellCommand(event.target.value) })
                                        }
                                        placeholder={needsCommand ? 'review-change' : 'What starts the CLI'}
                                        spellCheck={false}
                                        className={`${inputClass} mt-1 font-mono`}
                                    />
                                </label>
                            </div>
                        </details>
                    </RowCard>
                );
            })}
            <AddButton
                onClick={() =>
                    onChange([
                        ...reviewers,
                        {
                            name: reviewers.length === 0 ? 'security' : '',
                            agent: options.agents.includes('codex') ? 'codex' : sandboxed(options.agents)[0],
                            approvals: 1,
                        },
                    ])
                }
            >
                Add an AI reviewer
            </AddButton>
        </div>
    );
}

function Money({ cents, onChange }: { cents: number; onChange: (cents: number) => void }) {
    return (
        <span className="inline-flex items-center overflow-hidden rounded-lg border border-rule bg-white focus-within:outline-3 focus-within:outline-offset-2 focus-within:outline-amber">
            <span className="border-r border-rule bg-paper px-3 py-1.5 text-sm text-muted">$</span>
            <input
                type="number"
                inputMode="decimal"
                aria-label="Most one run may spend, in dollars"
                min={0}
                step={0.5}
                defaultValue={(cents / 100).toFixed(2)}
                onChange={(event) => {
                    const amount = Number.parseFloat(event.target.value);
                    if (!Number.isNaN(amount) && amount >= 0) onChange(Math.round(amount * 100));
                }}
                style={{ outline: 'none' }}
                className="w-28 px-3 py-1.5 text-sm tabular-nums"
            />
            <span className="pr-3 text-sm text-muted">per run</span>
        </span>
    );
}
