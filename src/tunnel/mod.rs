pub mod ssh;
pub mod ssm;

use std::collections::VecDeque;
use std::future::Future;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use ssh::SshTunnel;
use ssm::SsmTunnel;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::process::{Child, ChildStderr};
use tokio::task::JoinSet;

const STDERR_LIMIT: usize = 4096;

struct TunnelProcess {
    child: Child,
    // JoinSet はトンネルの drop 時にもパイプの読み取りを中止する。
    stderr_task: JoinSet<()>,
}

impl TunnelProcess {
    fn new(child: Child) -> Self {
        Self {
            child,
            stderr_task: JoinSet::new(),
        }
    }

    async fn establish(mut child: Child, port: u16, kind: &str) -> Result<Self> {
        let mut stderr = child
            .stderr
            .take()
            .context("トンネルの標準エラーを取得できません")?;
        let mut tail = StderrTail::default();
        let outcome = {
            let startup = async {
                tokio::select! {
                    biased;
                    status = child.wait() => Ok(Some(status?)),
                    ready = wait_for_port(port) => ready.map(|()| None),
                }
            };
            tokio::pin!(startup);
            tokio::select! {
                result = &mut startup => result,
                () = tail.read_from(&mut stderr) => startup.await,
            }
        };
        match outcome {
            Ok(Some(status)) => {
                // 終了直前の出力を読む。ProxyCommand の子孫がパイプを持つ場合は EOF を待ち切らない。
                let _ =
                    tokio::time::timeout(Duration::from_millis(100), tail.read_from(&mut stderr))
                        .await;
                let message = tail.message();
                let message = message.trim();
                if message.is_empty() {
                    bail!("{kind} トンネルが終了しました ({status})");
                }
                bail!("{kind}: {message} ({status})");
            }
            Err(e) => {
                let _ = child.kill().await;
                bail!("{kind} トンネルのポート待機に失敗しました: {e}");
            }
            Ok(None) => {
                let mut process = Self::new(child);
                process.stderr_task.spawn(async move {
                    let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
                });
                Ok(process)
            }
        }
    }

    async fn kill(&mut self) {
        let _ = self.child.kill().await;
        self.stderr_task.shutdown().await;
    }
}

/// 起動中の標準エラーは末尾だけ保持する。改行のない出力にも同じ上限を適用する。
#[derive(Default)]
struct StderrTail {
    bytes: VecDeque<u8>,
    starts_mid_line: bool,
}

impl StderrTail {
    async fn read_from(&mut self, stderr: &mut ChildStderr) {
        let mut chunk = [0; STDERR_LIMIT];
        while let Ok(count @ 1..) = stderr.read(&mut chunk).await {
            let discard = (self.bytes.len() + count).saturating_sub(STDERR_LIMIT);
            if discard > 0 {
                self.starts_mid_line = self.bytes[discard - 1] != b'\n';
                self.bytes.drain(..discard);
            }
            self.bytes.extend(&chunk[..count]);
        }
    }

    fn message(&mut self) -> String {
        let output = String::from_utf8_lossy(self.bytes.make_contiguous());
        let mut text = output.trim_end();
        if self.starts_mid_line {
            if let Some((_, complete_lines)) = text.split_once('\n') {
                text = complete_lines;
            }
        }
        // 初回接続時のホスト鍵登録通知は長いので、1 行のフッターには失敗の原因を先に出す。
        let ordered = match text.split_once('\n') {
            Some((notice, rest)) if notice.starts_with("Warning: Permanently added ") => {
                format!("{rest}\n{notice}")
            }
            _ => text.to_owned(),
        };
        ordered.replace(char::is_control, " ")
    }
}

pub enum Tunnel {
    Ssh(SshTunnel),
    Ssm(SsmTunnel),
}

impl Tunnel {
    pub async fn kill(&mut self) {
        match self {
            Tunnel::Ssh(t) => t.kill().await,
            Tunnel::Ssm(t) => t.kill().await,
        }
    }
}

/// 旧トンネルの終了を待ってから、新しいトンネルを起動する。
///
/// 終了を待たずに起動すると、同じ local_port でまだ待ち受けている旧トンネルに
/// `wait_for_port` が繋がり、新しいトンネルの確立と取り違える。
pub async fn replace<F>(old: Option<Tunnel>, start: F) -> Result<Tunnel>
where
    F: Future<Output = Result<Tunnel>>,
{
    if let Some(mut old) = old {
        old.kill().await;
    }
    start.await
}

/// トンネルを起動する前に、ローカルポートで何も待ち受けていないことを確かめる。
///
/// `wait_for_port` は接続できたことだけで確立とみなすので、旧トンネルや無関係なサービスが
/// 先に待ち受けていると、そこへ繋いだまま成功扱いになる。判定も `wait_for_port` と同じ
/// 127.0.0.1 への connect で行う（bind での確認は、macOS では 0.0.0.0 や [::] の
/// ワイルドカードで待ち受けている相手を見逃す。どちらも 127.0.0.1 への接続を受ける）。
pub async fn ensure_port_free(port: u16) -> Result<()> {
    if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
        bail!(
            "ローカルポート {} はすでに使われています。別のトンネルやサービスを止めるか、local_port を変えてください",
            port
        );
    }
    Ok(())
}

/// ローカルポートが開くまで待機（500ms 間隔、最大 5 秒）
async fn wait_for_port(port: u16) -> Result<()> {
    let addr = format!("127.0.0.1:{}", port);
    for _ in 0..10 {
        if TcpStream::connect(&addr).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    bail!("ポート {} への接続がタイムアウトしました（5秒）", port);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::process::Command;

    #[tokio::test]
    async fn tunnel_exit_reports_stderr_without_waiting_for_inherited_pipe() {
        let child = Command::new("sh")
            .args([
                "-c",
                "sleep 3 & printf 'AccessDenied\nConnection closed\n' >&2; exit 37",
            ])
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            TunnelProcess::establish(child, 0, "SSM"),
        )
        .await
        .expect("子プロセスの終了後も待機している");
        let message = result.err().expect("トンネルが確立した").to_string();
        assert!(message.contains("AccessDenied"), "{message}");
        assert!(message.contains("Connection closed"), "{message}");
        assert!(!message.contains('\n'), "{message:?}");
    }

    #[tokio::test]
    async fn tunnel_exit_keeps_the_cause_visible_after_large_stderr() {
        let child = Command::new("sh")
            .args([
                "-c",
                r#"dd if=/dev/zero bs=65536 count=32 2>/dev/null | tr '\000' x >&2
                   printf '\nPermission denied (publickey).\n' >&2; exit 255"#,
            ])
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let error = TunnelProcess::establish(child, 0, "SSH")
            .await
            .err()
            .expect("トンネルが確立した");
        let message = error.to_string();
        assert!(
            message.starts_with("SSH: Permission denied (publickey)."),
            "診断の先頭に原因がない"
        );
    }

    #[tokio::test]
    async fn tunnel_exit_shows_auth_error_before_host_registration_notice() {
        let child = Command::new("sh")
            .args([
                "-c",
                r#"printf "%s\n" "Warning: Permanently added 'bastion' (ED25519) to the list of known hosts." \
                   "demo@bastion: Permission denied (publickey)." >&2; exit 255"#,
            ])
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let error = TunnelProcess::establish(child, 0, "SSH")
            .await
            .err()
            .expect("トンネルが確立した");
        let message = error.to_string();
        assert!(
            message.starts_with("SSH: demo@bastion: Permission denied (publickey)."),
            "{message}"
        );
        assert!(message.contains("Warning: Permanently added"), "{message}");
    }

    #[tokio::test]
    async fn tunnel_exit_without_stderr_reports_status() {
        let child = Command::new("sh")
            .args(["-c", "exit 53"])
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let error = TunnelProcess::establish(child, 0, "SSH")
            .await
            .err()
            .expect("トンネルが確立した");
        assert!(error.to_string().contains("53"), "{error}");
    }

    #[tokio::test]
    async fn tunnel_drains_large_stderr_after_port_opens() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut child = Command::new("sh")
            .args([
                "-c",
                "read go && dd if=/dev/zero bs=65536 count=32 >&2 2>/dev/null && printf done",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut gate = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let _tunnel = TunnelProcess::establish(child, port, "SSH").await.unwrap();
        gate.write_all(b"go\n").await.unwrap();
        let mut done = [0; 4];
        tokio::time::timeout(Duration::from_secs(2), output.read_exact(&mut done))
            .await
            .expect("標準エラーへの書き込みが詰まった")
            .unwrap();
        assert_eq!(&done, b"done");
    }

    #[tokio::test]
    async fn ensure_port_free_rejects_port_with_listener() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(ensure_port_free(port).await.is_err());

        drop(listener);
        assert!(ensure_port_free(port).await.is_ok());
    }

    #[tokio::test]
    async fn replace_waits_for_old_tunnel_to_exit_before_starting() {
        let child = tokio::process::Command::new("sleep")
            .arg("30")
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pid = child.id().unwrap().to_string();
        let old = Tunnel::Ssh(SshTunnel::from_child(child));

        let old_alive_at_start = AtomicBool::new(true);
        let start = async {
            // kill -0 は対象プロセスが残っていれば成功する
            let alive = std::process::Command::new("kill")
                .args(["-0", &pid])
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success();
            old_alive_at_start.store(alive, Ordering::SeqCst);
            bail!("起動処理の代わり")
        };
        let result = tokio::time::timeout(Duration::from_secs(5), replace(Some(old), start)).await;

        assert!(result.expect("replace がタイムアウトした").is_err());
        assert!(!old_alive_at_start.load(Ordering::SeqCst));
    }
}
