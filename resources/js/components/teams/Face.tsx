import { agentName } from '../agents';
import { Icon } from '../icons';
import { Logo, agentLogos } from '../logos';

/** The agents' face: whoever makes them, or a terminal for the project's own command. */
export function Face({ agent, className = 'size-5' }: { agent: string; className?: string }) {
    return agentLogos[agent] ? (
        <Logo service={agentLogos[agent]} name={agentName(agent)} bare size={className} />
    ) : (
        <Icon name="terminal" className={className} />
    );
}
