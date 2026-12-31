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
                        A server for AI tools (MCP) with an https address. If Claude or ChatGPT can already use your
                        system, it has one.
                    </li>
                    <li>
                        A tool that lists the tickets or tasks, and one that reads a single one with its text. Both say
                        that they only read. Tollgate calls no others.
                    </li>
                    <li>
                        A sign-in on that same server that takes in new apps by itself (OAuth). If it sends people back
                        only to addresses it knows, it has to allow this one:
                    </li>
                </ul>
                <ul className="rounded-xl border border-rule text-ink">
                    <Copied label="Your Tollgate" value={origin} />
                </ul>
            </div>
        </details>
    );
}
