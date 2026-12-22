mod claude;
mod quickstart;
mod setup;
mod tollgate;

use laravel::schedule::{self, Schedule};

// `serve` runs the scheduler each minute (`app::run_timed_jobs`), and a cron entry may as well,
// so each job runs on one of them; the database cache store is shared between them.
#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule
        .command("workflow:recover")
        .every_five_minutes()
        .on_one_runner();
    schedule.command("workflow:prune").daily().on_one_runner();
    schedule
        .command("tollgate:check-merges")
        .every_fifteen_minutes()
        .on_one_runner();
    schedule.command("tollgate:audit-deliveries").daily().on_one_runner();
    schedule.command("tollgate:collect-signals").hourly().on_one_runner();
    schedule
        .command("tollgate:check-policy-repositories")
        .every_five_minutes()
        .on_one_runner();
    schedule.command("tollgate:follow-up-proposals").daily().on_one_runner();
    schedule.command("tollgate:export").every_minute().on_one_runner();
}
