import { usePage } from '@inertiajs/react';

import type { SharedProps } from '../../types';
import { Icon } from '../icons';
import { asksOn } from './asks';
import { askThis } from './store';

/** What a person can ask an AI about the page they are on, one press away. */
export default function AskBar({ claude }: { claude: boolean }) {
    const page = usePage<SharedProps & { errors?: Record<string, string> }>();
    const asks = asksOn(page.component, page.props, claude);
    if (asks.length === 0) return null;
    return (
        <div className="-mx-4 mb-5 flex [scrollbar-width:none] items-center gap-2 overflow-x-auto px-4 sm:mx-0 sm:flex-wrap sm:px-0">
            <span className="flex shrink-0 items-center gap-1.5 text-xs font-medium text-sign">
                <Icon name="helper" className="size-4" />
                Ask AI
            </span>
            {asks.map((ask) => (
                <button
                    key={ask.says}
                    type="button"
                    onClick={() => void askThis(ask, page.url, page.props.errors ?? {})}
                    className="shrink-0 rounded-full border border-rule bg-white px-3 py-1.5 text-xs hover:border-sign hover:text-sign"
                >
                    {ask.says}
                </button>
            ))}
        </div>
    );
}
