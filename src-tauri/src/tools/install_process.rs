use std::process::{Command, Output, Stdio};
use std::time::Duration;
use tokio::io::AsyncReadExt;

use crate::error::{LauncherError, Result};

pub(super) async fn output(command: Command, limit: Duration) -> Result<Output> {
    let mut command = tokio::process::Command::from(command);
    command
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| LauncherError::Other(format!("installer process: {error}")))?;
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let result = tokio::time::timeout(limit, async {
        tokio::try_join!(
            child.wait(),
            stdout.read_to_end(&mut out),
            stderr.read_to_end(&mut err)
        )
    })
    .await;
    match result {
        Ok(Ok((status, _, _))) => Ok(Output {
            status,
            stdout: out,
            stderr: err,
        }),
        other => {
            // Reap our helper before the caller drops its temporary package.
            child
                .kill()
                .await
                .map_err(|error| LauncherError::Other(format!("stop installer helper: {error}")))?;
            match other {
                Err(_) => Err(LauncherError::Installation("INSTALL_TIMEOUT")),
                Ok(Err(error)) => Err(LauncherError::Other(format!("installer process: {error}"))),
                _ => unreachable!(),
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn command(script: &str) -> Command {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("cmd.exe");
        cmd.creation_flags(0x08000000);
        cmd.args(["/d", "/c", script]);
        cmd
    }

    #[tokio::test]
    async fn reports_success_failure_and_timeout_without_installing() {
        let result = output(command("echo ok"), Duration::from_secs(15))
            .await
            .unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "ok");
        let result = output(command("exit 20"), Duration::from_secs(15))
            .await
            .unwrap();
        assert_eq!(result.status.code(), Some(20));
        assert!(matches!(
            output(
                command("for /L %i in (1,0,2) do @rem waiting"),
                Duration::from_millis(100)
            )
            .await,
            Err(LauncherError::Installation("INSTALL_TIMEOUT"))
        ));
    }
}
