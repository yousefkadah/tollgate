import { useState } from 'react';

import { Icon } from '../icons';
import type { OnePress } from '../integrations/services';
import { Dot } from '../overview';
import { inputClass, kinds, ServiceMark } from './kinds';
import { Relayed } from './slack';

/** Where a person hears from Tollgate at one service, and how they change that. */
export default function AddressTile({
    medium,
    saved,
    value,
    forget,
    error,
    onValue,
    onForget,
    onePress,
    connect,
    busy = false,
}: {
    medium: 'slack' | 'teams';
    /** The channel's name, or its address's host and last characters. */
    saved: string | null;
    value: string;
    forget: boolean;
    error?: string | null;
    onValue: (value: string) => void;
    onForget: (forget: boolean) => void;
    /** Set where the person can choose a channel at the service, instead of pasting its address. */
    onePress?: OnePress | null;
    connect?: () => void;
    busy?: boolean;
}) {
    const [pasting, setPasting] = useState(false);
    const connected = saved !== null && !forget;
    const { name, placeholder, help } = kinds[medium];
    const chooses = Boolean(onePress && connect);
    return (
        <div
            className={`flex min-w-0 flex-col rounded-xl border p-4 ${connected ? 'border-good ring-1 ring-good/50' : 'border-rule'}`}
        >
            <div className="flex items-center gap-3">
                <ServiceMark kind={medium} />
                <div className="min-w-0">
                    <p className="font-medium">{name}</p>
                    <p className={`flex items-center gap-1.5 text-xs ${connected ? 'text-sign' : 'text-muted'}`}>
                        {connected ? (
                            <Icon name="connected" className="size-3.5" />
                        ) : (
                            <Dot color="bg-rule" size="size-2" />
                        )}
                        {connected ? 'Connected' : forget ? 'Removed when you save' : 'Not connected'}
                    </p>
                </div>
            </div>
            {connected && <p className="mt-2 truncate font-mono text-xs text-muted">{saved}</p>}
            {chooses && !connected && !forget && !pasting && (
                <div className="mt-3 space-y-2 text-xs text-muted">
                    <button
                        type="button"
                        onClick={connect}
                        disabled={busy}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-sign bg-white px-4 py-1.5 text-sm font-medium text-sign hover:bg-sign hover:text-white disabled:opacity-60"
                    >
                        {busy ? 'Opening…' : 'Connect'}
                        <span className="sr-only"> {name}</span>
                        {!busy && <Icon name="arrow" className="size-3.5" />}
                    </button>
                    <p>
                        You choose the channel there, or only yourself.
                        {onePress && <Relayed onePress={onePress} />}
                    </p>
                </div>
            )}
            {(chooses ? pasting : !connected || pasting) && !forget && (
                <div className="mt-3">
                    <label className="sr-only" htmlFor={`${medium}_webhook`}>
                        The address of your {name} channel
                    </label>
                    <input
                        id={`${medium}_webhook`}
                        type="password"
                        autoComplete="off"
                        value={value}
                        onChange={(event) => onValue(event.target.value)}
                        placeholder={placeholder}
                        className={`${inputClass} font-mono`}
                    />
                    <p className="mt-1 text-xs text-muted">{help}</p>
                </div>
            )}
            {error && (
                <p role="alert" className="mt-1 text-xs text-stop">
                    {error}
                </p>
            )}
            {(saved !== null || chooses) && (
                <div className="mt-auto flex flex-wrap gap-x-3 gap-y-1 pt-3 text-xs">
                    {chooses && connected && (
                        <button type="button" className="text-sign hover:underline" onClick={connect} disabled={busy}>
                            Choose another channel
                        </button>
                    )}
                    {!forget && (
                        <button
                            type="button"
                            className={
                                chooses ? 'text-muted hover:text-sign hover:underline' : 'text-sign hover:underline'
                            }
                            onClick={() => {
                                onValue('');
                                setPasting(!pasting);
                            }}
                        >
                            {pasting
                                ? connected
                                    ? 'Keep the saved one'
                                    : `Choose it at ${name}`
                                : chooses
                                  ? 'Paste an address instead'
                                  : 'Replace'}
                        </button>
                    )}
                    {saved !== null && (
                        <button
                            type="button"
                            className="text-muted hover:text-stop hover:underline"
                            onClick={() => onForget(!forget)}
                        >
                            {forget ? 'Keep it' : 'Remove'}
                        </button>
                    )}
                </div>
            )}
        </div>
    );
}
