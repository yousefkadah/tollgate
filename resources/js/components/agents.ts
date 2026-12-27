import { agentLogos } from './logos';
import { OWN_COMPUTER, agentLabels } from './rules/summary';

export const agentName = (agent: string) => (agent === OWN_COMPUTER ? 'Claude Code' : (agentLabels[agent] ?? agent));

/** An agent's name where there is room for a word or two. */
export const agentShort = (agent: string) => (agentLogos[agent] ? agentName(agent) : 'Your agent');
