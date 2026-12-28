use laravel::queue::Queueable;
use laravel::time::ToSpan;
use laravel::workflow::{Run, workflow};

use super::run_agent::after_the_agent;
use crate::actions::runs;
use crate::actions::teams::{self, Led};
use crate::models::{JobKind, RunMode};
use crate::support::heap;
use crate::workers::{coordinator, finished};

/// A run whose task several agents share: seal, have the lead plan the parts, wait for a
/// person to start them if they asked to, run each step's parts at the same time and join
/// them. A test writer has the first step to itself. From the scope check on it is a run like
/// any other.
#[derive(Queueable)]
pub struct RunTeam {
    pub agent_run_id: u64,
    pub mode: RunMode,
    /// Whether registered workers run the agents and the checks.
    pub on_workers: bool,
    /// Whether the person who started the run runs its agents, on their own computer.
    pub on_own_computer: bool,
    /// Whether there is nothing to plan: one agent writes the tests and another the code.
    #[serde(default)]
    pub without_lead: bool,
    /// Whether the first step is a test writer's.
    #[serde(default)]
    pub tests_first: bool,
    /// Whether to rest a moment around each step, so that it gets a queue job of its own. One
    /// job has an hour, and the agents of one step may take half of it.
    pub rests: bool,
}

#[workflow(name = "tollgate.team_run")]
impl RunTeam {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        let id = self.agent_run_id;
        let mut done = run.inbox_for(teams::parts_token(id));

        run.step("seal", heap(|| runs::seal(id))).await?;

        let elsewhere = match (self.on_own_computer, self.on_workers) {
            (true, _) => Some(JobKind::Person),
            (false, true) => Some(JobKind::Agent),
            (false, false) => None,
        };
        let led = if self.without_lead {
            Led::Starts
        } else if let Some(kind) = elsewhere {
            let job = run.step("lead job", heap(|| coordinator::queue(id, kind))).await?;
            run.wait_for(finished(id, kind))
                .timeout(coordinator::patience(kind))
                .await?;
            run.step("lead", heap(|| teams::finish_lead(id, job))).tries(1).await?
        } else {
            run.step("lead", heap(|| teams::lead(id))).tries(1).await?
        };
        match led {
            Led::Over => return Ok(()),
            Led::Waits => run.wait_for(teams::plan_token(id)).await.map(drop)?,
            Led::Starts => {}
        }

        let steps = run.step("team", heap(|| teams::steps(id))).await?;
        for step in 1..=steps {
            if self.rests {
                run.sleep(1.seconds()).await?;
            }
            let opened = run
                .step(format!("open {step}"), heap(|| teams::open_step(id, step, elsewhere)))
                .tries(1)
                .await?;
            // The tests are tried without the code while the next agents write it.
            let tries_tests = self.tests_first && step == teams::TESTS_STEP + 1;
            if let Some(kind) = elsewhere {
                let mut open = opened;
                let mut trial = None;
                if tries_tests && self.on_workers {
                    trial = run.step("tests alone", heap(|| teams::queue_trial(id))).await?;
                    open.extend(trial);
                } else if tries_tests {
                    run.step("tests alone", heap(|| teams::try_tests_aside(id)))
                        .tries(1)
                        .await?;
                }
                while !open.is_empty() {
                    let waits_for = match open.iter().all(|job| Some(*job) == trial) {
                        true => JobKind::Checks,
                        false => kind,
                    };
                    // Each answer starts the wait anew, so few workers can do many parts.
                    let Some(job) = done.next().timeout(coordinator::patience(waits_for)).await? else {
                        let goes_on = run
                            .step(format!("late {step}"), heap(|| teams::out_of_time(open)))
                            .tries(1)
                            .await?;
                        if !goes_on {
                            return Ok(());
                        }
                        break;
                    };
                    // One that came in at the last moment may be heard of twice.
                    if !open.contains(&job.job) {
                        continue;
                    }
                    open.retain(|other| *other != job.job);
                    let goes_on = run
                        .step(format!("part {}", job.job), heap(|| teams::finish_part(job.job)))
                        .tries(1)
                        .await?;
                    if !goes_on {
                        return Ok(());
                    }
                }
            } else {
                run.step(format!("work {step}"), heap(|| teams::work(id, opened, tries_tests)))
                    .tries(1)
                    .await?;
            }
            if !run
                .step(format!("join {step}"), heap(|| teams::join(id, step)))
                .tries(1)
                .await?
            {
                return Ok(());
            }
        }

        if self.rests {
            run.sleep(1.seconds()).await?;
        }
        heap(|| after_the_agent(run, id, self.mode, self.on_workers)).await
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        runs::fail(self.agent_run_id, &error.to_string()).await
    }
}
