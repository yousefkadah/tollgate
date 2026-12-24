use std::path::PathBuf;

use laravel::console::{Console, command};

use crate::actions::backups::{self, Problem};
use crate::actions::runs;

/// Put everything Tollgate keeps into one file, while it runs: people, projects, rules, runs,
/// journals, evidence and delivered changes.
#[command("tollgate:backup")]
pub async fn backup(
    /// The folder it goes into. Otherwise TOLLGATE_BACKUP_DIR, or storage/backups.
    #[arg(long)]
    to: Option<PathBuf>,
    /// Only if TOLLGATE_BACKUP_DIR is set and the newest there is a day old.
    #[arg(long)]
    when_due: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let set = backups::dir();
    if when_due && !set.as_deref().is_some_and(backups::is_due) {
        return Ok(0);
    }
    let dir = to.unwrap_or_else(backups::folder);
    let file = match backups::make(&dir, runs::settings().backup_keep).await {
        Ok(file) => file,
        Err(Problem::Refused(why)) => {
            console.error(why);
            return Ok(1);
        }
        Err(Problem::Failed(error)) => return Err(error),
    };
    if when_due {
        return Ok(0);
    }
    console.success(format!("Everything is in {}", file.display()));
    console.line(
        "Keep a copy of it on another computer. The keys in .env aren't in it: keep APP_KEY and \
         TOLLGATE_EVIDENCE_KEY somewhere else, because a backup can't be opened without its APP_KEY.",
    );
    Ok(0)
}

/// Put a backup back into this Tollgate, which must be an empty one. Stop `serve` meanwhile.
#[command("tollgate:restore")]
pub async fn restore(
    /// The file `tollgate:backup` made, or - to read it from standard input.
    file: PathBuf,
    console: &mut Console,
) -> laravel::Result<u8> {
    let restoring = async {
        if file.as_os_str() == "-" {
            return backups::restore_from(&mut std::io::stdin()).await;
        }
        backups::restore(&file).await
    };
    let restored = match restoring.await {
        Ok(restored) => restored,
        Err(Problem::Refused(why)) => {
            console.error(why);
            return Ok(1);
        }
        Err(Problem::Failed(error)) => return Err(error),
    };
    console.success(format!(
        "Tollgate is as it was on {}, with {}, {} and {}.",
        restored.about.made_at.strftime("%Y-%m-%d at %H:%M UTC"),
        counted(restored.people, "person", "people"),
        counted(restored.projects, "project", "projects"),
        counted(restored.runs, "run", "runs"),
    ));
    if restored.ended > 0 {
        console.line(format!(
            "Under way then, and stopped now: {}. Start again what you still need.",
            counted(restored.ended as u64, "run", "runs"),
        ));
    }
    console.warn(
        "Whatever changed since then is undone. Whoever was removed since is back, and so are tokens cancelled \
         since: look at the People page first. Everyone signs in again.",
    );
    if !restored.broken.is_empty() {
        console.error(format!(
            "The journal of {} doesn't add up. It was changed outside Tollgate, before the backup or in it.",
            restored.broken.join(", ")
        ));
        return Ok(1);
    }
    Ok(0)
}

fn counted(count: u64, one: &str, many: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    }
}
