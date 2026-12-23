use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;
use laravel::validation::Validate;
use serde::{Deserialize, Serialize};
use tollgate_core::rules::EffectiveScope;
use tollgate_core::team::{Drafted, MAX_PARTS, Plan};

/// How a team of agents shares a run's task, and how far it is.
#[model]
pub struct TeamPlan {
    pub id: u64,
    /// The run whose task it is. Its own agent is the lead, which wrote the plan.
    pub agent_run_id: u64,
    /// Whether a person wants to read the plan before anyone starts.
    pub see_first: bool,
    /// What the lead answered.
    #[serde(skip)]
    pub answer: Option<String>,
    /// The plan the team follows: the lead's, or what a person made of it.
    pub plan: Option<Json<StoredPlan>>,
    /// Why the lead's answer holds no plan, if it doesn't.
    pub failure: Option<String>,
    /// Whether a person changed the lead's plan before the team started.
    #[default]
    pub changed: bool,
    /// Who started the team. `None` with `started_at` set if nobody asked to see the plan.
    pub started_by_id: Option<u64>,
    pub started_at: Option<Timestamp>,
    /// How many steps are done and joined.
    #[default]
    pub joined_steps: i32,
    /// The tree every joined part makes of the source, which the next step starts from.
    pub tree_hash: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A plan as it is kept and shown. The trust core reads it again wherever it is used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Validate)]
pub struct StoredPlan {
    pub summary: String,
    pub parts: Vec<StoredPart>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Validate)]
pub struct StoredPart {
    pub title: String,
    pub task: String,
    pub paths: Vec<String>,
    pub step: u32,
}

impl From<&Plan> for StoredPlan {
    fn from(plan: &Plan) -> StoredPlan {
        StoredPlan {
            summary: plan.summary().to_string(),
            parts: plan
                .parts()
                .iter()
                .map(|part| StoredPart {
                    title: part.title().to_string(),
                    task: part.task().to_string(),
                    paths: part.paths().iter().map(|reach| reach.as_str().to_string()).collect(),
                    step: part.step(),
                })
                .collect(),
        }
    }
}

impl StoredPlan {
    /// The plan, if the trust core still takes it from `most` agents under `scope`.
    pub fn read(&self, scope: &EffectiveScope, most: usize) -> Result<Plan, String> {
        let parts = self
            .parts
            .iter()
            .map(|part| Drafted {
                title: part.title.clone(),
                task: part.task.clone(),
                paths: part.paths.clone(),
                step: part.step,
            })
            .collect();
        Plan::new(&self.summary, parts, scope, most)
    }

    /// The plan of a team that has started: its size was checked when it did.
    pub fn started(&self, scope: &EffectiveScope) -> laravel::Result<Plan> {
        self.read(scope, MAX_PARTS)
            .map_err(|why| laravel::Error::msg(format!("the team's plan can't be read any more: {why}")))
    }
}
