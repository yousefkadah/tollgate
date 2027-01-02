//! Tollgate's trust core.
//!
//! Everything that decides whether an AI agent's change can be trusted lives in this
//! crate, with no third-party dependencies, so it stays small enough to audit:
//!
//! - [`hash`]: SHA-256 and unambiguous, domain-separated hashing of fields.
//! - [`glob`]: repo-relative path patterns such as `src/**` or `tests/*.rs`.
//! - [`rules`]: code-scope rules per level (org, team, repo) that can only tighten.
//! - [`tree`]: content manifests of a source tree and the changes between two of them.
//! - [`seal`]: the exact source an agent starts from: one commit plus named uncommitted paths.
//! - [`sandbox`]: running an agent under the rules, in Docker, in E2B or (for development)
//!   locally.
//! - [`agent`]: Claude Code, Codex CLI and Gemini CLI in headless mode, and any Agent
//!   Client Protocol agent, run inside a sandbox with only the routed model's key.
//! - [`patch`]: the exact patch, built from manifests rather than the agent's `.git`.
//! - [`bundle`]: a sealed tree carried to a worker, and an agent's changes carried back,
//!   checked as they are unpacked.
//! - [`verify`]: required checks rerun on the patched seal in a fresh, offline sandbox.
//! - [`wish`]: a wish that touches several projects, taken apart into tasks: what an agent
//!   suggests, what a person makes of it, and in which order the tasks start.
//! - [`proof`]: the same steps on the code before a change and with it, to see that a bug is
//!   gone, written by an agent that never sees the change.
//! - [`scope`]: checks a set of changes against the effective scope rules.
//! - [`candidate`]: binds an approval to the exact sealed source, diff, checks and rules.
//! - [`review`]: how many people must approve a change and who, with its risk score and
//!   the reason for every point.
//! - [`security`]: lists of what keeps a login, a payment or a campaign safe: which ones a task
//!   or a change touches, and what a second agent says of each point.
//! - [`folder`]: how far an approved change has got in the repository of whoever takes it home,
//!   and whether what is there is what was approved.
//! - [`audit`]: what became of a merged change on its branch: kept, reworked or reverted.
//! - [`improvement`]: the task Tollgate proposes from a production signal, and the narrower
//!   writable paths such a run gets.
//! - [`routing`]: the cheapest model route the rules allow, and what a run may spend.
//! - [`own_computer`]: Claude Code run by a person on their own computer: when the rules
//!   allow it, and when it reaches the share of their week they set.
//! - [`automatic`]: what Tollgate starts by itself: another attempt when checks failed, and
//!   tickets someone marked.
//! - [`team`]: several agents that share one task: who may write what, and joining what they
//!   made into one change.
//! - [`test_writer`]: an agent that writes the tests and one that writes the code, held apart
//!   by where each may write.
//! - [`harness`]: the files that tell agents how to work: which they are, which of them an agent
//!   is given, and which of them a change touches.
//! - [`lesson`]: what one run learned about a project, when that counts, and how the runs
//!   after it are told.
//! - [`solo`]: when one person alone may approve their own rule change, and add projects
//!   from the console.
//! - [`people`]: what letting someone in or raising their role takes, who sees a project, and
//!   how long a session or an API token holds.
//! - [`microsoft`] and [`github`]: signing in with an account the company gave someone: which
//!   answers count, and whom they name.
//! - [`vouching`]: which account such a person may open here, and whose word it takes that an
//!   app lets people in.
//! - [`second_step`]: the code that follows a password: which moments count, and that none
//!   opens twice.
//! - [`plan`]: a person's own ChatGPT plan: what a sign-in must prove, and the token
//!   limits that stop it.
//! - [`helper`]: what the setup helper, an AI model, may be told and may suggest.
//! - [`connect`]: which answers connect a code host, and where its app counts.
//! - [`tracker`]: which tools of a tracker that an organization built itself may be called, to
//!   list its tasks and read one.
//! - [`gateway`]: which model calls the gateway may forward: the run's model and
//!   endpoints only, and no tool that runs at the provider.
//! - [`model_key`]: which variable a route may read its key from, and the only servers that
//!   key may go to.
//! - [`ticket`]: the ticket text an agent reads, with hidden parts removed and reported.
//! - [`codeowners`]: who owns each changed path, read from the sealed base revision.
//! - [`journal`]: a hash-chained, tamper-evident log of run events.
//! - [`evidence`]: the exact bytes signed in a delivered change's in-toto statement.
//!
//! The control plane (the Laravel Rust app at the repo root) calls into this crate; the
//! crate never calls back out. It runs only `git`, `docker` and, inside a sandbox, the
//! agent as external programs. The little JSON it reads and writes for agents is handled
//! by a small private parser, not a crate.
//!
//! Blocking filesystem and process work here is meant to run on a blocking thread
//! (`task::spawn_blocking` in the app).

pub mod agent;
pub mod audit;
pub mod automatic;
pub mod bundle;
pub mod candidate;
pub mod codeowners;
pub mod connect;
pub mod error;
pub mod evidence;
pub mod folder;
pub mod gateway;
mod git;
pub mod github;
pub mod glob;
pub mod guide;
pub mod harness;
pub mod hash;
pub mod helper;
pub mod improvement;
pub mod journal;
mod json;
pub mod lesson;
pub mod microsoft;
pub mod model_key;
pub mod own_computer;
pub mod patch;
pub mod people;
pub mod plan;
pub mod policy;
pub mod proof;
pub mod request;
pub mod review;
pub mod routing;
pub mod rules;
pub mod sandbox;
pub mod scope;
pub mod seal;
pub mod second_step;
pub mod security;
pub mod shortening;
pub mod solo;
pub mod structure;
pub mod team;
pub mod test_writer;
pub mod ticket;
pub mod tracker;
pub mod tree;
pub mod verify;
pub mod vouching;
pub mod wish;

pub use error::{Error, Result};
