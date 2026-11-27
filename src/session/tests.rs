use super::*;

fn tempfile_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "lazydb-session-test-{}-{}",
        std::process::id(),
        name
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("session.json")
}

fn make_tab(content: &str) -> TabSnapshot {
    TabSnapshot {
        name: "Query".to_string(),
        content: content.to_string(),
        cursor_row: 0,
        cursor_col: 0,
    }
}

#[test]
fn load_returns_empty_state_when_file_missing() {
    let path = tempfile_path("missing");
    let store = SessionStore::with_path(path);
    let state = store.load().state;
    assert!(state.connections.is_empty());
}

#[test]
fn save_then_load_round_trip_preserves_per_connection_tabs() {
    let path = tempfile_path("round_trip");
    let store = SessionStore::with_path(path);

    let mut state = SessionState::default();
    state.set(
        "prod-db".to_string(),
        ConnectionSession {
            tabs: vec![make_tab("SELECT 1;"), make_tab("SELECT 2;")],
            active_tab: 1,
        },
    );
    state.set(
        "local".to_string(),
        ConnectionSession {
            tabs: vec![make_tab("SHOW TABLES;")],
            active_tab: 0,
        },
    );

    store.save(&state).unwrap();
    let loaded = store.load().state;

    let prod = loaded.get("prod-db").expect("prod-db session exists");
    assert_eq!(prod.tabs.len(), 2);
    assert_eq!(prod.tabs[1].content, "SELECT 2;");
    assert_eq!(prod.active_tab, 1);

    let local = loaded.get("local").expect("local session exists");
    assert_eq!(local.tabs.len(), 1);
    assert_eq!(local.tabs[0].content, "SHOW TABLES;");
}

#[test]
fn load_moves_corrupt_file_aside_and_save_writes_new_content() {
    let path = tempfile_path("corrupt");
    std::fs::write(&path, "{broken").unwrap();
    let store = SessionStore::with_path(path.clone());

    let outcome = store.load();
    let mut state = outcome.state;
    state.set(
        "db".to_string(),
        ConnectionSession {
            tabs: vec![make_tab("SELECT 1;")],
            active_tab: 0,
        },
    );
    store.save(&state).unwrap();

    let dir = path.parent().unwrap();
    let backups: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("session.json.corrupt.")
        })
        .collect();
    assert_eq!(backups.len(), 1, "退避先が 1 つだけ作られていない: {:?}", backups);
    assert_eq!(std::fs::read(&backups[0]).unwrap(), b"{broken");

    let saved = store.load();
    assert!(saved.recovery.is_none());
    assert_eq!(saved.state.get("db").unwrap().tabs[0].content, "SELECT 1;");

    let recovery = outcome.recovery.expect("退避したことが報告されていない");
    assert_eq!(recovery.moved_to.as_ref().ok(), Some(&backups[0]));
    assert!(!recovery.cause.is_empty());
}

#[test]
fn save_fails_without_touching_existing_file_when_temp_file_cannot_be_written() {
    let path = tempfile_path("save_fails");
    std::fs::write(&path, "original bytes").unwrap();
    // 一時ファイルの位置にディレクトリを置いて、書き込みを失敗させる
    let mut tmp_name = path.file_name().unwrap().to_os_string();
    tmp_name.push(format!(".tmp.{}", std::process::id()));
    std::fs::create_dir(path.with_file_name(tmp_name)).unwrap();
    let store = SessionStore::with_path(path.clone());

    let result = store.save(&SessionState::default());

    assert!(result.is_err(), "一時ファイルに書けないのに Ok を返した");
    assert_eq!(std::fs::read(&path).unwrap(), b"original bytes");
}

#[test]
fn load_accepts_missing_optional_fields() {
    let path = tempfile_path("partial");
    std::fs::write(
        &path,
        r#"{"connections":{"db1":{"tabs":[{"name":"Query","content":"SELECT 1"}]}}}"#,
    )
    .unwrap();
    let store = SessionStore::with_path(path);
    let loaded = store.load().state;
    let db1 = loaded.get("db1").expect("db1 session exists");
    assert_eq!(db1.tabs.len(), 1);
    assert_eq!(db1.tabs[0].cursor_row, 0);
    assert_eq!(db1.active_tab, 0);
}

#[test]
fn set_overwrites_existing_connection_entry() {
    let mut state = SessionState::default();
    state.set(
        "db".to_string(),
        ConnectionSession {
            tabs: vec![make_tab("old")],
            active_tab: 0,
        },
    );
    state.set(
        "db".to_string(),
        ConnectionSession {
            tabs: vec![make_tab("new1"), make_tab("new2")],
            active_tab: 1,
        },
    );
    let s = state.get("db").unwrap();
    assert_eq!(s.tabs.len(), 2);
    assert_eq!(s.tabs[0].content, "new1");
    assert_eq!(s.active_tab, 1);
}
