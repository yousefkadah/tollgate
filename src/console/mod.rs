mod claude;
mod quickstart;
mod setup;
mod tollgate;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("workflow:recover").every_five_minutes();
    schedule.command("workflow:prune").daily();
    schedule.command("tollgate:check-merges").every_fifteen_minutes();
    schedule.command("tollgate:audit-deliveries").daily();
    schedule.command("tollgate:collect-signals").hourly();
    schedule
        .command("tollgate:check-policy-repositories")
        .every_five_minutes();
    schedule.command("tollgate:follow-up-proposals").daily();
    schedule.command("tollgate:export").every_minute();
}
