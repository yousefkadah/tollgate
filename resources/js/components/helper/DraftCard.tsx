import { eventShort } from '../events';
import { Icon, type IconName } from '../icons';
import { systemName } from '../integrations/known';
import { Logo } from '../logos';
import { ChangeList, changes } from '../rules/summary';
import { type Draft, type DraftForm, openDraft } from './store';

const forms: Record<DraftForm, { title: string; icon: IconName }> = {
    integration: { title: 'Connect a service', icon: 'integrations' },
    project: { title: 'Add a project', icon: 'folder' },
    route: { title: 'Add a model', icon: 'models' },
    rules: { title: 'Stricter rules', icon: 'rules' },
    channel: { title: 'Add a shared channel', icon: 'notifications' },
    run: { title: 'Start a run', icon: 'runs' },
    send_back: { title: 'Send it back with notes', icon: 'reverted' },
    lesson: { title: 'Tell every agent', icon: 'lessons' },
    page: { title: 'Open the page', icon: 'arrow' },
};

const services: Record<string, string> = {
    github: 'GitHub',
    gitlab: 'GitLab',
    azure_devops: 'Azure DevOps',
    bitbucket: 'Bitbucket',
    jira: 'Jira',
    linear: 'Linear',
    own_system: 'Your own system',
    sentry: 'Sentry',
    pagerduty: 'PagerDuty',
    datadog: 'Datadog',
    anthropic: 'Anthropic',
    openai: 'OpenAI',
    google: 'Google',
    slack: 'Slack',
    teams: 'Microsoft Teams',
    webhook: 'Another system',
    local: 'This computer',
};

const pages: Record<string, string> = {
    '/accounts': 'your accounts',
    '/exports': 'Exports',
    '/harness': 'Harness',
    '/improvements': 'Proposals',
    '/integrations': 'Integrations',
    '/lessons': 'Lessons',
    '/metrics': 'Metrics',
    '/notifications': 'Notifications',
    '/routes': 'Models',
    '/rule-sets': 'Rules',
    '/runs': 'Runs',
};

/** The values worth reading before opening the form, in its own words. */
function values(draft: Draft): [string, string | undefined][] {
    switch (draft.form) {
        case 'integration':
            return [
                ['Address', draft.fields.url],
                ['Email', draft.fields.email],
                ['Organization', draft.fields.organization],
            ];
        case 'project':
            return [
                ['Where', services[draft.fields.host] ?? draft.fields.host],
                ['Account', draft.fields.account],
                ['Folder', draft.fields.folder],
                ['Repository', draft.fields.repo],
                ['Name', draft.fields.name],
                ['Branch', draft.fields.branch],
                ['Check', draft.fields.check],
                ['Protected', draft.fields.protected],
                ['Image', draft.fields.image],
            ];
        case 'route':
            return [
                ['Name', draft.fields.name],
                ['Model', draft.fields.model],
                ['Key from', draft.fields.credential.replace('env:', '')],
            ];
        case 'channel':
            return [
                ['Name', draft.fields.name],
                ['Team', draft.fields.team],
                ['Hears about', draft.fields.events?.map((event) => eventShort[event]).join(', ')],
            ];
        case 'run':
            return [
                ['Task', draft.fields.task],
                ['Mode', draft.fields.mode],
                ['Who works on it', draft.fields.team ? 'A team of agents' : undefined],
                ['Tests', draft.fields.tests_first ? 'Written first, by another agent' : undefined],
            ];
        case 'send_back':
            return [['Notes for the agent', draft.fields.notes]];
        case 'lesson':
            return [
                ['What they are told', draft.fields.text],
                ['About', draft.fields.path],
            ];
        default:
            return [];
    }
}

const called = (service: string) => (service === 'own_system' && systemName()) || (services[service] ?? service);

/** What a form is for, once its values say so. */
function title(draft: Draft): { text: string; logo?: string } {
    switch (draft.form) {
        case 'integration':
            return {
                text: `Connect ${called(draft.fields.provider)}`,
                logo: draft.fields.provider,
            };
        case 'route':
            return { text: `Add a model from ${services[draft.fields.provider]}`, logo: draft.fields.provider };
        case 'rules':
            return { text: draft.fields.name };
        case 'send_back':
            return { text: `Send run #${draft.fields.run} back` };
        default:
            return { text: forms[draft.form].title };
    }
}

/** A form an AI filled in: its values, and the button that opens it. Nothing is sent from here. */
export default function DraftCard({ draft }: { draft: Draft }) {
    if (draft.form === 'page') {
        return (
            <button
                type="button"
                onClick={() => openDraft(draft)}
                className="mt-2 flex items-center gap-2 rounded-lg bg-sign px-3.5 py-2 text-sm font-medium text-white hover:bg-sign-deep"
            >
                Open {pages[draft.href] ?? 'the page'}
                <Icon name="arrow" />
            </button>
        );
    }
    const { text, logo } = title(draft);
    const shown = values(draft).filter(([, value]) => value);
    return (
        <div className="mt-2 overflow-hidden rounded-xl border border-live bg-white text-sm shadow-sm">
            <p className="flex items-center gap-2.5 border-b border-rule bg-tint/60 px-3.5 py-2.5 font-medium">
                {logo ? (
                    <Logo service={logo} name="" bare size="size-4" />
                ) : (
                    <Icon name={forms[draft.form].icon} className="size-4 text-sign" />
                )}
                <span className="min-w-0 truncate">{text}</span>
            </p>
            {draft.form === 'rules' ? (
                <div className="px-3.5 py-1">
                    <ChangeList
                        items={changes(draft.before ?? null, draft.fields.document)}
                        empty="Open the form to read what changes."
                        stacked
                    />
                </div>
            ) : (
                shown.length > 0 && (
                    <dl className="space-y-2 px-3.5 py-3">
                        {shown.map(([label, value]) => (
                            <div key={label}>
                                <dt className="text-xs text-muted">{label}</dt>
                                <dd className="max-h-40 overflow-y-auto break-words whitespace-pre-wrap">{value}</dd>
                            </div>
                        ))}
                    </dl>
                )
            )}
            <div className={`px-3.5 pb-3.5 ${draft.form === 'rules' || shown.length > 0 ? 'pt-1' : 'pt-3.5'}`}>
                <button
                    type="button"
                    onClick={() => openDraft(draft)}
                    className="flex w-full items-center justify-center gap-2 rounded-lg bg-sign px-3.5 py-2 font-medium text-white hover:bg-sign-deep"
                >
                    Open the form, filled in
                    <Icon name="arrow" />
                </button>
                <p className="mt-2 text-center text-xs text-muted">Nothing is saved until you send that form.</p>
            </div>
        </div>
    );
}
