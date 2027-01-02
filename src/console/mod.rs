mod ask;
mod backup;
mod claude;
mod claude_alone;
mod claude_start;
mod claude_team;
mod go_on;
mod guide;
mod handing_over;
mod people;
mod prepare_project;
mod projects;
mod proof;
mod quickstart;
mod security;
mod server;
mod setup;
mod study;
mod take_home;
mod task_box;
mod tollgate;
mod wishes;

use laravel::prelude::*;
use laravel::schedule::{self, Schedule};

use crate::actions::restorations;

// `serve` runs the scheduler each minute (`app::run_timed_jobs`), and a cron entry may as well,
// so each job runs on one of them; the database cache store is shared between them.
//
// The scheduler never makes up a missed minute, and a laptop is often asleep at midnight, so
// nothing is daily: the audits, follow-ups and pruning only do what is due and not done yet.
//
// One that was put back from a backup waits before it reaches anyone (`restorations`). Until then
// it only looks after itself.
#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule
        .command("workflow:recover")
        .every_five_minutes()
        .on_one_runner();
    schedule.command("workflow:prune").hourly().on_one_runner();
    schedule
        .command("tollgate:check-merges")
        .when(restorations::acts)
        .every_fifteen_minutes()
        .on_one_runner();
    schedule
        .command("tollgate:check-requests")
        .when(restorations::acts)
        .every_minute()
        .on_one_runner()
        .without_overlapping_for(1.hours());
    schedule
        .command("tollgate:check-limits")
        .when(restorations::acts)
        .every_minute()
        .on_one_runner();
    schedule
        .command("tollgate:follow-up-requests")
        .when(restorations::acts)
        .every_five_minutes()
        .on_one_runner()
        .without_overlapping_for(1.hours());
    schedule
        .command("tollgate:audit-deliveries")
        .when(restorations::acts)
        .hourly()
        .on_one_runner()
        .without_overlapping_for(3.hours());
    schedule
        .command("tollgate:check-connections")
        .when(restorations::acts)
        .hourly()
        .on_one_runner();
    schedule
        .command("tollgate:collect-signals")
        .when(restorations::acts)
        .hourly()
        .on_one_runner();
    schedule
        .command("tollgate:check-policy-repositories")
        .when(restorations::acts)
        .every_five_minutes()
        .on_one_runner();
    schedule
        .command("tollgate:follow-up-proposals")
        .when(restorations::acts)
        .hourly()
        .on_one_runner()
        .without_overlapping_for(3.hours());
    schedule
        .command("tollgate:export")
        .when(restorations::acts)
        .every_minute()
        .on_one_runner();
    schedule
        .command("tollgate:backup --when-due")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(6.hours());
}
