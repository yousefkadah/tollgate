mod ask;
mod backup;
mod claude;
mod claude_start;
mod claude_team;
mod guide;
mod people;
mod projects;
mod quickstart;
mod server;
mod setup;
mod study;
mod task_box;
mod tollgate;

use laravel::prelude::*;
use laravel::schedule::{self, Schedule};

// `serve` runs the scheduler each minute (`app::run_timed_jobs`), and a cron entry may as well,
// so each job runs on one of them; the database cache store is shared between them.
//
// The scheduler never makes up a missed minute, and a laptop is often asleep at midnight, so
// nothing is daily: the audits, follow-ups and pruning only do what is due and not done yet.
#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule
        .command("workflow:recover")
        .every_five_minutes()
        .on_one_runner();
    schedule.command("workflow:prune").hourly().on_one_runner();
    schedule
        .command("tollgate:check-merges")
        .every_fifteen_minutes()
        .on_one_runner();
    schedule
        .command("tollgate:check-requests")
        .every_minute()
        .on_one_runner()
        .without_overlapping_for(1.hours());
    schedule.command("tollgate:check-limits").every_minute().on_one_runner();
    schedule
        .command("tollgate:follow-up-requests")
        .every_five_minutes()
        .on_one_runner()
        .without_overlapping_for(1.hours());
    schedule
        .command("tollgate:audit-deliveries")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(3.hours());
    schedule.command("tollgate:check-connections").hourly().on_one_runner();
    schedule.command("tollgate:collect-signals").hourly().on_one_runner();
    schedule
        .command("tollgate:check-policy-repositories")
        .every_five_minutes()
        .on_one_runner();
    schedule
        .command("tollgate:follow-up-proposals")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(3.hours());
    schedule.command("tollgate:export").every_minute().on_one_runner();
    schedule
        .command("tollgate:backup --when-due")
        .hourly()
        .on_one_runner()
        .without_overlapping_for(6.hours());
}
