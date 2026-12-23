//! This machine's Docker, asked through its client.

use laravel::process::Process;
use laravel::time::ToSpan;

/// What Docker answers to `args`, `None` if it says no, or why it can't be asked at all.
pub async fn ask(args: &[&str]) -> Result<Option<String>, String> {
    let command: Vec<&str> = std::iter::once("docker").chain(args.iter().copied()).collect();
    match Process::new(command).timeout(30.seconds()).run().await {
        Ok(result) if result.successful() => Ok(Some(result.output().into_owned())),
        Ok(_) => Ok(None),
        Err(_) => Err("Docker doesn't answer. Is it installed and running?".to_string()),
    }
}

/// Why this machine can't start a container, or `None` if its Docker answers. The client is
/// there even when Docker itself isn't, so this asks for the server's version.
pub async fn unavailable() -> Option<String> {
    match ask(&["version", "--format", "{{.Server.Version}}"]).await {
        Ok(Some(_)) => None,
        Ok(None) => Some("Docker isn't running.".to_string()),
        Err(problem) => Some(problem),
    }
}
