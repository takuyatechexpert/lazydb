#[cfg(test)]
mod tests;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabSnapshot {
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub cursor_row: usize,
    #[serde(default)]
    pub cursor_col: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConnectionSession {
    pub tabs: Vec<TabSnapshot>,
    #[serde(default)]
    pub active_tab: usize,
}

/// セッションファイルのルート構造。
/// 接続名をキーにしたタブ群を保持する（TablePlus 流の per-connection 永続化）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionState {
    /// 接続名 -> その接続で開いていたタブ群
    #[serde(default)]
    pub connections: BTreeMap<String, ConnectionSession>,
}

impl SessionState {
    pub fn get(&self, connection: &str) -> Option<&ConnectionSession> {
        self.connections.get(connection)
    }

    pub fn set(&mut self, connection: String, session: ConnectionSession) {
        self.connections.insert(connection, session);
    }
}

/// `SessionStore::load` の結果。読み込んだ状態と、読めずに退避したときの報告を持つ。
#[derive(Debug, Default)]
pub struct LoadOutcome {
    pub state: SessionState,
    /// ファイルはあったが読み込めなかった・壊れていたときだけ Some
    pub recovery: Option<Recovery>,
}

/// 読み込めなかったセッションファイルを退避した結果。
#[derive(Debug)]
pub struct Recovery {
    /// 読み込めなかったセッションファイルのパス
    pub path: PathBuf,
    /// 読み込めなかった原因（読み込みエラー・パースエラーの文字列）
    pub cause: String,
    /// 退避先のパス。退避の rename に失敗したときはその原因
    pub moved_to: std::result::Result<PathBuf, String>,
}

/// クエリタブの内容を `~/.local/share/lazydb/session.json` に永続化するストア。
pub struct SessionStore {
    path: PathBuf,
}

impl SessionStore {
    pub fn new() -> Self {
        let path = dirs_or_default().join("session.json");
        Self { path }
    }

    #[cfg(test)]
    pub fn with_path(path: PathBuf) -> Self {
        Self { path }
    }

    /// 保存済みセッションを読み込む。
    ///
    /// ファイルが無ければ空の状態を返す。読み込めない・壊れているときは、終了時の保存で
    /// 上書きして消さないよう、元のファイルを `<ファイル名>.corrupt.<UNIX 秒>` へ退避してから
    /// 空の状態を返し、退避したことを `recovery` で知らせる。
    pub fn load(&self) -> LoadOutcome {
        let cause = match std::fs::read_to_string(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return LoadOutcome::default(),
            Err(e) => e.to_string(),
            Ok(content) => match serde_json::from_str(&content) {
                Ok(state) => {
                    return LoadOutcome {
                        state,
                        recovery: None,
                    }
                }
                Err(e) => e.to_string(),
            },
        };
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup = self.sibling_path(&format!(".corrupt.{}", secs));
        let moved_to = std::fs::rename(&self.path, &backup)
            .map(|_| backup)
            .map_err(|e| e.to_string());
        LoadOutcome {
            state: SessionState::default(),
            recovery: Some(Recovery {
                path: self.path.clone(),
                cause,
                moved_to,
            }),
        }
    }

    /// セッションを保存する。同じディレクトリの一時ファイルに書いてから差し替えるので、
    /// 失敗しても既存のファイルは変わらない。
    pub fn save(&self, state: &SessionState) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("セッションディレクトリを作成できません: {:?}", parent))?;
        }
        let content = serde_json::to_string_pretty(state)
            .context("セッションのシリアライズに失敗しました")?;
        // 複数のインスタンスが同時に終了しても混ざらないよう、一時ファイル名に PID を入れる
        let tmp = self.sibling_path(&format!(".tmp.{}", std::process::id()));
        std::fs::write(&tmp, content)
            .with_context(|| format!("セッションを書き込めません: {:?}", tmp))?;
        // 差し替え後のファイルが既定の権限で見えないよう、rename の前に権限を付ける
        ensure_secure_permissions(&tmp);
        std::fs::rename(&tmp, &self.path)
            .with_context(|| format!("セッションを書き込めません: {:?}", self.path))?;
        Ok(())
    }

    /// セッションファイルと同じディレクトリにある、ファイル名に `suffix` を足したパス
    fn sibling_path(&self, suffix: &str) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(suffix);
        self.path.with_file_name(name)
    }
}

#[cfg(unix)]
fn ensure_secure_permissions(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path) {
        let mode = metadata.permissions().mode() & 0o777;
        if mode != 0o600 {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
}

#[cfg(not(unix))]
fn ensure_secure_permissions(_path: &std::path::Path) {}

fn dirs_or_default() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("~/.local/share"))
        .join("lazydb")
}
