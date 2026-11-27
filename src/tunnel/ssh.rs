use anyhow::{Context, Result};
use tokio::process::Command;

use super::{ensure_port_free, TunnelProcess};

pub struct SshTunnel {
    process: TunnelProcess,
}

impl SshTunnel {
    /// SSH トンネルを起動する
    /// `ssh_user` が None の場合は ~/.ssh/config の User 設定に委譲する
    pub async fn start(
        ssh_host: &str,
        ssh_user: Option<&str>,
        remote_db_host: &str,
        remote_db_port: u16,
        local_port: u16,
    ) -> Result<Self> {
        let forward = format!(
            "{}:{}:{}",
            local_port, remote_db_host, remote_db_port
        );

        let destination = match ssh_user {
            Some(user) => format!("{}@{}", user, ssh_host),
            None => ssh_host.to_string(),
        };

        ensure_port_free(local_port).await?;

        let child = Command::new("ssh")
            .arg("-L")
            .arg(&forward)
            .arg("-N")
            .arg("-o").arg("StrictHostKeyChecking=no")
            .arg("-o").arg("ExitOnForwardFailure=yes")
            .arg("-o").arg("ServerAliveInterval=15")
            .arg(&destination)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("SSH プロセスの起動に失敗しました")?;

        let process = TunnelProcess::establish(child, local_port, "SSH").await?;
        Ok(Self { process })
    }

    pub async fn kill(&mut self) {
        self.process.kill().await;
    }

    #[cfg(test)]
    pub(crate) fn from_child(child: tokio::process::Child) -> Self {
        Self {
            process: TunnelProcess::new(child),
        }
    }
}
