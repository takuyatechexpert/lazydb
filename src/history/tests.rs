use super::*;
use std::path::PathBuf;

fn temp_store() -> HistoryStore {
    let dir = std::env::temp_dir().join(format!("lazydb_test_{}", uuid::Uuid::new_v4()));
    let path = dir.join("history.ndjson");
    HistoryStore { path }
}

#[test]
fn append_and_load_all() {
    let store = temp_store();
    store.append("SELECT 1", "local", 1, 10).unwrap();

    let entries = store.load_all().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].query, "SELECT 1");
    assert_eq!(entries[0].connection, "local");
    assert_eq!(entries[0].rows, 1);
    assert_eq!(entries[0].duration_ms, 10);
}

#[test]
fn append_multiple() {
    let store = temp_store();
    store.append("SELECT 1", "local", 1, 10).unwrap();
    store.append("SELECT 2", "local", 2, 20).unwrap();
    store.append("SELECT 3", "staging", 3, 30).unwrap();

    let entries = store.load_all().unwrap();
    assert_eq!(entries.len(), 3);
}

#[test]
fn search_filters_by_query() {
    let store = temp_store();
    store.append("SELECT * FROM users", "local", 10, 50).unwrap();
    store.append("SELECT * FROM orders", "local", 5, 30).unwrap();
    store.append("INSERT INTO logs", "local", 0, 10).unwrap();

    let results = store.search("users").unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].query, "SELECT * FROM users");
}

#[test]
fn search_returns_newest_first() {
    let store = temp_store();
    store.append("SELECT 1", "local", 1, 10).unwrap();
    store.append("SELECT 2", "local", 2, 20).unwrap();

    let results = store.search("SELECT").unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].query, "SELECT 2");
    assert_eq!(results[1].query, "SELECT 1");
}

#[test]
fn load_all_returns_empty_when_file_not_exists() {
    let store = HistoryStore {
        path: PathBuf::from("/tmp/lazydb_nonexistent_dir/history.ndjson"),
    };
    let entries = store.load_all().unwrap();
    assert!(entries.is_empty());
}

#[test]
fn search_with_empty_filter_returns_all() {
    let store = temp_store();
    store.append("SELECT 1", "local", 1, 10).unwrap();
    store.append("INSERT INTO t", "local", 0, 5).unwrap();

    let results = store.search("").unwrap();
    assert_eq!(results.len(), 2);
}

#[test]
fn max_entries_truncation() {
    let store = temp_store();
    // 1002件追加
    for i in 0..1002 {
        store
            .append(&format!("SELECT {}", i), "local", 1, 10)
            .unwrap();
    }

    let entries = store.load_all().unwrap();
    assert_eq!(entries.len(), 1000);
    // 最古の 0, 1 が消えている
    assert_eq!(entries[0].query, "SELECT 2");
    assert_eq!(entries[999].query, "SELECT 1001");
}

/// temp_store と同じパスに、ディレクトリを作ってから `content` を書いたストアを返す
fn temp_store_with_content(content: &[u8]) -> HistoryStore {
    let store = temp_store();
    std::fs::create_dir_all(store.path.parent().unwrap()).unwrap();
    std::fs::write(&store.path, content).unwrap();
    store
}

#[test]
fn append_fails_without_writing_when_file_is_unreadable() {
    let original = [0xff, 0xfe, b'\n'];
    let store = temp_store_with_content(&original);

    let result = store.append("SELECT 1", "local", 1, 10);

    assert!(result.is_err(), "読み込めないのに追記が成功した");
    assert_eq!(std::fs::read(&store.path).unwrap(), original);
}

#[test]
fn append_keeps_unparseable_lines() {
    let valid = serde_json::to_string(&HistoryEntry {
        id: "1".to_string(),
        query: "SELECT 1".to_string(),
        connection: "local".to_string(),
        executed_at: Utc::now(),
        rows: 1,
        duration_ms: 10,
    })
    .unwrap();
    let store = temp_store_with_content(format!("{}\n{{broken\n", valid).as_bytes());

    store.append("SELECT 2", "local", 2, 20).unwrap();

    let content = std::fs::read_to_string(&store.path).unwrap();
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(lines.len(), 3, "{:?}", lines);
    assert_eq!(lines[0], valid);
    assert_eq!(lines[1], "{broken");
    let appended: HistoryEntry = serde_json::from_str(lines[2]).unwrap();
    assert_eq!(appended.query, "SELECT 2");
}
