import { Copied } from './Copied';

/** What an organization's own system has to have, for whoever runs it. */
export default function SystemNeeds({ name, origin }: { name: string; origin: string }) {
    return (
        <details className="rounded-xl border border-rule bg-white p-4 text-sm">
            <summary className="cursor-pointer font-medium">What {name} needs</summary>
            <div className="mt-3 space-y-3 text-muted">
                <p>Show this to whoever runs it:</p>
                <ul className="list-disc space-y-2 pl-5">
                    <li>
                        One of these two, with an https address:
                        <ul className="mt-2 list-[circle] space-y-2 pl-5">
                            <li>An API with a file that describes it (OpenAPI 3), which anyone may read.</li>
                            <li>
                                A server for AI tools (MCP). If Claude or ChatGPT can already use your system, it has
                                one.
                            </li>
                        </ul>
                    </li>
                    <li>
                        A list of the tickets or tasks, and a way to read a single one with its text. Both only read.
                        Tollgate uses nothing else.
                    </li>
                    <li>
                        A sign-in on that same server that takes in new apps by itself (OAuth). An API does that at{' '}
                        <code>oauth/register</code>, beside its other requests. If it sends people back only to
                        addresses it knows, it has to allow this one:
                    </li>
                </ul>
                <ul className="rounded-xl border border-rule text-ink">
                    <Copied label="Your Tollgate" value={origin} />
                </ul>
            </div>
        </details>
    );
}
