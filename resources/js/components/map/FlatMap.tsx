import { agentShort } from '../agents';
import { OWN_COMPUTER } from '../rules/summary';
import { type LoopWay, LoopScene, type Place, hostNames, places, short } from './LoopScene';
import { Floor, Held, Note, type PathState, Pin } from './drawing';
import type { Story, Told } from './story';

const pinUp: Record<Place, number> = {
    project: 66,
    model: 66,
    agent: 126,
    gate: 156,
    checks: 100,
    you: 122,
    host: 66,
};

const noteAt: Partial<Record<Place, [number, number]>> = { gate: [664, -24], checks: [838, 46] };

/** The way each step takes the run, drawn as gone once the step is done. */
const wayOf: Record<string, LoopWay> = {
    sealed: 'seal',
    agent: 'talk',
    scope: 'patch',
    verified: 'through',
    delivered: 'ship',
};

/** The run as a flat drawing, for a browser that can't draw its road. */
export function FlatMap({
    told,
    story,
    index,
    here,
}: {
    told: Told;
    story: Story;
    /** The step it shows, and the one the run is at. */
    index: number;
    here: number;
}) {
    const { run, steps } = told;
    const sentBack = run.status === 'sent_back' && index === here;
    const part = run.team_run_id !== null;
    const delivers = run.mode === 'build' && !part;
    const checked = run.mode !== 'analyze' && !part;
    const own = run.agent === OWN_COMPUTER;
    const waitedFor = story.at === 'you' && story.tone === 'you' && !sentBack;

    const paths: Partial<Record<LoopWay, PathState>> = {};
    steps.slice(0, index).forEach((step) => {
        if (step.state === 'done' && wayOf[step.key]) paths[wayOf[step.key]] = 'passed';
    });
    if (steps[index].state === 'done' && wayOf[steps[index].key]) paths[wayOf[steps[index].key]] = 'passed';
    const reachedPerson = steps.slice(0, index + 1).some((step) => step.key === 'approved' && step.state !== 'waiting');
    if (reachedPerson) paths.result = 'passed';
    if (run.attempt > 1) paths.back = 'passed';
    // A run that ended lies still, unless someone looks back at how a step went.
    const ended = index === here && steps[here].state !== 'current' && !sentBack;
    const moving = steps[index].state === 'waiting' ? [] : story.moving;
    for (const { way } of moving)
        paths[way] = story.tone === 'bad' ? 'bad' : story.tone === 'you' || way === 'back' ? 'you' : 'on';
    if (ended && story.tone !== 'bad') for (const { way } of moving) paths[way] = 'passed';
    const gateShut = steps[index].key === 'scope' && story.tone === 'bad';
    if (gateShut) paths.patch = 'bad';

    const at = (key: string) => steps.findIndex((step) => step.key === key);
    const beyond = (key: string) => at(key) !== -1 && at(key) < index && steps[at(key)].state === 'done';
    const on = (key: string) => steps[index].key === key;
    const checksOn = on('verified') || story.at === 'checks';

    return (
        <Floor label={`${story.title}. ${story.text}`} focus={places[story.at]} paused={false}>
            <LoopScene
                names={{
                    project: short(told.project.name),
                    agent: told.team ? (told.team.led ? 'Your team' : 'Two agents') : agentShort(run.agent),
                    person: person(told),
                    host: hostNames[told.project.code_host],
                }}
                room={own ? (told.requester.you ? 'Your computer' : 'Their computer') : 'Sandbox'}
                hostSign={told.project.code_host === 'local' ? 'folder' : 'request'}
                checked={checked}
                delivers={delivers}
                lit={{ [story.at]: story.tone }}
                paths={paths}
                moving={ended ? [] : moving}
                agent={
                    (on('agent') || on('tests') || on('plan')) && story.tone === 'bad'
                        ? 'bad'
                        : (on('agent') || on('tests') || (on('plan') && story.tone !== 'you')) &&
                            steps[index].state !== 'waiting'
                          ? 'work'
                          : 'rest'
                }
                crew={on('plan') ? 1 : told.team?.plan?.parts.length}
                wall={run.tests_first && !part && !on('plan') ? (beyond('tests') ? 'shut' : 'open') : undefined}
                waitedFor={waitedFor}
                gate={
                    gateShut
                        ? 'bad'
                        : (on('scope') && steps[index].state === 'done') || beyond('scope')
                          ? 'open'
                          : 'idle'
                }
                checks={
                    beyond('verified') && !checksOn
                        ? 'passed'
                        : !checksOn || steps[index].state === 'waiting'
                          ? 'off'
                          : story.tone === 'bad'
                            ? 'bad'
                            : story.tone === 'done'
                              ? 'passed'
                              : 'busy'
                }
                centre={
                    delivers
                        ? {
                              title: `Attempt ${sentBack && told.next ? told.next.number : run.attempt}`,
                              note: 'of your loop',
                              again: sentBack,
                          }
                        : null
                }
            >
                {gateShut && <Held at={[-6, -1.6]} kind="change" />}
                <Pin at={places[story.at]} up={pinUp[story.at]} tone={story.tone} />
                {story.note && noteAt[story.at] && (
                    <Note x={noteAt[story.at]![0]} y={noteAt[story.at]![1]} {...story.note} />
                )}
            </LoopScene>
        </Floor>
    );
}

/** The person at the end of the loop: this one, when the decision is or was theirs. */
function person({ run, approvers, canApprove, approvedByYou, requester, loopRules }: Told): string {
    // An analysis has nothing to approve: its findings go to whoever asked.
    if (run.mode === 'analyze') return requester.you ? 'You' : short(requester.name.split(' ')[0], 14);
    if (canApprove || approvedByYou) return 'You';
    if (approvers.length > 0) return short(approvers[0].split(' ')[0], 14);
    if (run.status === 'awaiting_approval') return 'A colleague';
    return requester.you && loopRules?.requester_may_approve ? 'You' : 'A person';
}
