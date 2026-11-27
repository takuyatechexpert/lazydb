use super::*;
use crate::tui::editor::EditorMode;
use crate::tui::scrollable::{dispatch_scroll_key, Scrollable};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;

// ── ヘルパー ──

fn test_app() -> App {
    let (tx, _rx) = mpsc::channel(10);
    // 保存が走っても書き込めないパスにして、実際の connections.yml に触れないようにする
    let connections_path = PathBuf::from("/nonexistent-lazydb-test/connections.yml");
    App::new(vec![], connections_path, AppConfig::default(), tx)
}

// ── Tab::new() ──

#[test]
fn tab_new_has_correct_id() {
    let tab = Tab::new(42);
    assert_eq!(tab.id, 42);
}

#[test]
fn tab_new_has_default_name() {
    let tab = Tab::new(1);
    assert_eq!(tab.name, "Query");
}

// ── add_tab() ──

#[test]
fn add_tab_increases_tab_count() {
    // Arrange
    let mut app = test_app();
    let initial_count = app.tabs.len();

    // Act
    app.add_tab();

    // Assert
    assert_eq!(app.tabs.len(), initial_count + 1);
}

#[test]
fn add_tab_activates_new_tab() {
    // Arrange
    let mut app = test_app();

    // Act
    app.add_tab();

    // Assert — 新しいタブがアクティブになっている
    let active_tab = &app.tabs[app.active_tab];
    assert_eq!(active_tab.name, "Query");
    // 初期タブ(id=1)の次なので id=2
    assert_eq!(active_tab.id, 2);
}

#[test]
fn add_tab_inserts_after_active_tab() {
    // Arrange
    let mut app = test_app();
    // 初期状態: [Tab(id=1)]、active_tab=0
    app.add_tab(); // [Tab(id=1), Tab(id=2)]、active_tab=1
    app.add_tab(); // [Tab(id=1), Tab(id=2), Tab(id=3)]、active_tab=2

    // active_tab を先頭に戻す
    app.active_tab = 0;

    // Act — 先頭タブがアクティブな状態で追加
    app.add_tab();

    // Assert — アクティブタブ(0)の直後(1)に挿入される
    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[1].id, 4);
}

#[test]
fn add_tab_at_max_sets_status_message() {
    // Arrange
    let mut app = test_app();
    // 初期1タブ + 9タブ追加 = 10タブ（上限）
    for _ in 0..9 {
        app.add_tab();
    }
    assert_eq!(app.tabs.len(), MAX_TABS);

    // Act — 上限で追加を試みる
    app.add_tab();

    // Assert — タブは増えず、ステータスメッセージが設定される
    assert_eq!(app.tabs.len(), MAX_TABS);
    assert!(app.status_message.is_some());
}

// ── close_tab() ──

#[test]
fn close_tab_removes_active_tab() {
    // Arrange
    let mut app = test_app();
    app.add_tab(); // 2タブになる
    assert_eq!(app.tabs.len(), 2);

    // Act
    app.close_tab();

    // Assert
    assert_eq!(app.tabs.len(), 1);
}

#[test]
fn close_tab_activates_right_neighbor() {
    // Arrange
    let mut app = test_app();
    app.add_tab();
    app.add_tab();
    // 3タブ: [Tab0, Tab1, Tab2]
    // active_tab=2（最後の add_tab で最新がアクティブ）

    // 中間のタブをアクティブにする
    app.active_tab = 1;
    let right_tab_id = app.tabs[2].id;

    // Act
    app.close_tab();

    // Assert — 右隣がアクティブになる
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[app.active_tab].id, right_tab_id);
}

#[test]
fn close_tab_at_right_end_activates_left_neighbor() {
    // Arrange
    let mut app = test_app();
    app.add_tab();
    // 2タブ: [Tab0, Tab1]、active_tab=1（右端）
    assert_eq!(app.active_tab, 1);
    let left_tab_id = app.tabs[0].id;

    // Act
    app.close_tab();

    // Assert — 左隣がアクティブになる
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[app.active_tab].id, left_tab_id);
}

#[test]
fn close_tab_does_nothing_when_only_one_tab() {
    // Arrange
    let mut app = test_app();
    assert_eq!(app.tabs.len(), 1);

    // Act
    app.close_tab();

    // Assert — タブは閉じられない
    assert_eq!(app.tabs.len(), 1);
}

// ── next_tab() ──

#[test]
fn next_tab_moves_to_next() {
    // Arrange
    let mut app = test_app();
    app.add_tab();
    app.add_tab();
    // 3タブ、active_tab を先頭に
    app.active_tab = 0;

    // Act
    app.next_tab();

    // Assert
    assert_eq!(app.active_tab, 1);
}

#[test]
fn next_tab_wraps_around_from_last_to_first() {
    // Arrange
    let mut app = test_app();
    app.add_tab();
    // 2タブ、active_tab=1（末尾）
    assert_eq!(app.active_tab, 1);

    // Act
    app.next_tab();

    // Assert — ラップアラウンドで先頭に戻る
    assert_eq!(app.active_tab, 0);
}

// ── prev_tab() ──

#[test]
fn prev_tab_moves_to_previous() {
    // Arrange
    let mut app = test_app();
    app.add_tab();
    // 2タブ、active_tab=1
    assert_eq!(app.active_tab, 1);

    // Act
    app.prev_tab();

    // Assert
    assert_eq!(app.active_tab, 0);
}

#[test]
fn prev_tab_wraps_around_from_first_to_last() {
    // Arrange
    let mut app = test_app();
    app.add_tab();
    // 2タブ、active_tab を先頭に
    app.active_tab = 0;

    // Act
    app.prev_tab();

    // Assert — ラップアラウンドで末尾に移動
    assert_eq!(app.active_tab, 1);
}

// ── 統合テスト: dispatch_scroll_key を経由した各ペインの状態遷移 ──

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl_key(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

// ── EditorState 経由の統合 ──

fn editor_with_lines(n: usize) -> editor::EditorState {
    let mut e = editor::EditorState::new();
    let text: Vec<String> = (0..n).map(|i| format!("line{}", i)).collect();
    e.set_content(&text.join("\n"));
    e
}

#[test]
fn dispatch_editor_j_advances_cursor_row() {
    let mut e = editor_with_lines(10);
    e.cursor = (0, 0);
    let handled = dispatch_scroll_key(&mut e, &key(KeyCode::Char('j')), 20);
    assert!(handled);
    assert_eq!(e.cursor, (1, 0));
}

#[test]
fn dispatch_editor_g_jumps_to_top() {
    let mut e = editor_with_lines(10);
    e.cursor = (5, 2);
    let handled = dispatch_scroll_key(&mut e, &key(KeyCode::Char('g')), 20);
    assert!(handled);
    assert_eq!(e.cursor, (0, 0));
}

#[test]
fn dispatch_editor_capital_g_jumps_to_bottom() {
    let mut e = editor_with_lines(10);
    e.cursor = (0, 0);
    let handled = dispatch_scroll_key(&mut e, &key(KeyCode::Char('G')), 20);
    assert!(handled);
    assert_eq!(e.cursor, (9, 0));
}

#[test]
fn dispatch_editor_ctrl_d_pages_down() {
    let mut e = editor_with_lines(50);
    e.cursor = (0, 0);
    let handled = dispatch_scroll_key(&mut e, &ctrl_key('d'), 20);
    assert!(handled);
    assert_eq!(e.cursor.0, 20);
}

#[test]
fn dispatch_editor_ctrl_u_pages_up() {
    let mut e = editor_with_lines(50);
    e.cursor = (30, 0);
    let handled = dispatch_scroll_key(&mut e, &ctrl_key('u'), 20);
    assert!(handled);
    assert_eq!(e.cursor.0, 10);
}

#[test]
fn dispatch_editor_capital_h_moves_40_left() {
    let line: String = "x".repeat(100);
    let mut e = editor::EditorState::new();
    e.set_content(&line);
    e.cursor = (0, 80);
    let handled = dispatch_scroll_key(&mut e, &key(KeyCode::Char('H')), 20);
    assert!(handled);
    assert_eq!(e.cursor.1, 40);
}

#[test]
fn dispatch_editor_capital_l_moves_40_right() {
    let line: String = "x".repeat(100);
    let mut e = editor::EditorState::new();
    e.set_content(&line);
    e.cursor = (0, 10);
    let handled = dispatch_scroll_key(&mut e, &key(KeyCode::Char('L')), 20);
    assert!(handled);
    assert_eq!(e.cursor.1, 50);
}

#[test]
fn dispatch_editor_plain_d_returns_false_for_delete_line_fallthrough() {
    // ctrl=false の 'd' は dispatch を素通りし、呼び出し元で delete_line に到達する設計
    let mut e = editor_with_lines(5);
    e.cursor = (2, 0);
    let handled = dispatch_scroll_key(&mut e, &key(KeyCode::Char('d')), 20);
    assert!(!handled);
    // dispatch 自体は何も変化させない
    assert_eq!(e.cursor, (2, 0));
}

#[test]
fn dispatch_editor_plain_u_returns_false_for_undo_fallthrough() {
    let mut e = editor_with_lines(5);
    e.cursor = (2, 0);
    let handled = dispatch_scroll_key(&mut e, &key(KeyCode::Char('u')), 20);
    assert!(!handled);
    assert_eq!(e.cursor, (2, 0));
}

// ── ResultsState 経由の統合 ──

fn make_results(rows: usize) -> results::ResultsState {
    let mut r = results::ResultsState::new();
    r.columns = vec!["a".to_string(), "b".to_string()];
    r.rows = (0..rows)
        .map(|i| vec![Some(format!("r{}_a", i)), Some(format!("r{}_b", i))])
        .collect();
    r.col_widths = vec![10, 10];
    r.status = results::ResultStatus::Success;
    r.total_rows = rows;
    r.visible_width = 10;
    r
}

#[test]
fn dispatch_results_j_advances_scroll_offset() {
    let mut r = make_results(10);
    r.scroll_offset = 0;
    let handled = dispatch_scroll_key(&mut r, &key(KeyCode::Char('j')), 20);
    assert!(handled);
    assert_eq!(r.scroll_offset, 1);
}

#[test]
fn dispatch_results_capital_g_jumps_to_last_row() {
    let mut r = make_results(10);
    r.scroll_offset = 0;
    let handled = dispatch_scroll_key(&mut r, &key(KeyCode::Char('G')), 20);
    assert!(handled);
    assert_eq!(r.scroll_offset, 9);
}

#[test]
fn dispatch_results_ctrl_d_pages_down() {
    let mut r = make_results(50);
    r.scroll_offset = 0;
    let handled = dispatch_scroll_key(&mut r, &ctrl_key('d'), 20);
    assert!(handled);
    assert_eq!(r.scroll_offset, 20);
}

#[test]
fn dispatch_results_h_retreats_h_scroll_by_4() {
    let mut r = make_results(10);
    r.h_scroll = 10;
    let handled = dispatch_scroll_key(&mut r, &key(KeyCode::Char('h')), 20);
    assert!(handled);
    assert_eq!(r.h_scroll, 6);
}

#[test]
fn dispatch_results_l_advances_h_scroll_by_4() {
    let mut r = make_results(10);
    r.col_widths = vec![50, 50];
    r.visible_width = 10;
    r.h_scroll = 0;
    let handled = dispatch_scroll_key(&mut r, &key(KeyCode::Char('l')), 20);
    assert!(handled);
    assert_eq!(r.h_scroll, 4);
}

#[test]
fn dispatch_results_y_returns_false() {
    // 'y' は dispatch では捌かれず、呼び出し元の copy_current_row へ fallthrough する
    let mut r = make_results(10);
    let handled = dispatch_scroll_key(&mut r, &key(KeyCode::Char('y')), 20);
    assert!(!handled);
}

#[test]
fn dispatch_results_c_returns_false() {
    let mut r = make_results(10);
    let handled = dispatch_scroll_key(&mut r, &key(KeyCode::Char('c')), 20);
    assert!(!handled);
}

// ── SchemaState 経由の統合 ──

fn make_schema(n: usize) -> schema::SchemaState {
    let mut s = schema::SchemaState::new();
    for i in 0..n {
        s.tables.push(schema::TableEntry {
            name: format!("t{}", i),
            expanded: false,
            columns_loaded: false,
            columns_loading: false,
            columns: Vec::new(),
        });
    }
    s
}

#[test]
fn dispatch_schema_j_advances_cursor() {
    let mut s = make_schema(5);
    s.cursor = 1;
    let handled = dispatch_scroll_key(&mut s, &key(KeyCode::Char('j')), 20);
    assert!(handled);
    assert_eq!(s.cursor, 2);
}

#[test]
fn dispatch_schema_h_is_handled_but_noop() {
    // 'h' は dispatch される（handled=true）が、Schema は横スクロールが no-op
    let mut s = make_schema(5);
    s.cursor = 2;
    let handled = dispatch_scroll_key(&mut s, &key(KeyCode::Char('h')), 20);
    assert!(handled);
    assert_eq!(s.cursor, 2); // 変化なし
}

#[test]
fn dispatch_schema_capital_g_jumps_to_last_item() {
    let mut s = make_schema(8);
    s.cursor = 0;
    let handled = dispatch_scroll_key(&mut s, &key(KeyCode::Char('G')), 20);
    assert!(handled);
    assert_eq!(s.cursor, 7);
}

#[test]
fn dispatch_schema_ctrl_d_pages_down() {
    let mut s = make_schema(50);
    s.cursor = 0;
    let handled = dispatch_scroll_key(&mut s, &ctrl_key('d'), 20);
    assert!(handled);
    assert_eq!(s.cursor, 20);
}

// ── Editor Insert モード保護 ──
//
// handle_editor_insert_key は dispatch_scroll_key を呼ばないため、
// Char('H') / Char('G') などは insert_char に流れて文字入力になるべき。
// ここでは EditorState 単体で「Insert モードで insert_char を叩いた場合の挙動」を確認する。

#[test]
fn editor_insert_mode_capital_g_inserts_literal_g() {
    let mut e = editor::EditorState::new();
    e.mode = EditorMode::Insert;
    e.insert_char('G');
    assert_eq!(e.lines, vec!["G".to_string()]);
    assert_eq!(e.cursor, (0, 1));
}

#[test]
fn editor_insert_mode_capital_h_inserts_literal_h() {
    let mut e = editor::EditorState::new();
    e.mode = EditorMode::Insert;
    e.insert_char('H');
    assert_eq!(e.lines, vec!["H".to_string()]);
    assert_eq!(e.cursor, (0, 1));
}

// ── ペイン共通: 同じ KeyCode で「同じ概念の操作」が起きる ──

#[test]
fn capital_g_jumps_to_bottom_in_all_three_panes() {
    // Editor: 末尾行へ
    let mut e = editor_with_lines(10);
    e.cursor = (0, 0);
    assert!(dispatch_scroll_key(&mut e, &key(KeyCode::Char('G')), 20));
    assert_eq!(e.cursor.0, 9);

    // Results: 末尾行へ
    let mut r = make_results(10);
    r.scroll_offset = 0;
    assert!(dispatch_scroll_key(&mut r, &key(KeyCode::Char('G')), 20));
    assert_eq!(r.scroll_offset, 9);

    // Schema: 末尾アイテムへ
    let mut s = make_schema(10);
    s.cursor = 0;
    assert!(dispatch_scroll_key(&mut s, &key(KeyCode::Char('G')), 20));
    assert_eq!(s.cursor, 9);
}

#[test]
fn page_down_advances_by_20_in_all_three_panes() {
    let mut e = editor_with_lines(50);
    e.cursor = (0, 0);
    assert!(dispatch_scroll_key(&mut e, &key(KeyCode::PageDown), 20));
    assert_eq!(e.cursor.0, 20);

    let mut r = make_results(50);
    r.scroll_offset = 0;
    assert!(dispatch_scroll_key(&mut r, &key(KeyCode::PageDown), 20));
    assert_eq!(r.scroll_offset, 20);

    let mut s = make_schema(50);
    s.cursor = 0;
    assert!(dispatch_scroll_key(&mut s, &key(KeyCode::PageDown), 20));
    assert_eq!(s.cursor, 20);
}

// ── trait オブジェクト経由 (?Sized 制約の確認) ──

#[test]
fn dispatch_scroll_key_works_via_trait_object() {
    let mut e = editor_with_lines(10);
    e.cursor = (5, 0);
    {
        let dyn_ref: &mut dyn Scrollable = &mut e;
        let handled = dispatch_scroll_key(dyn_ref, &key(KeyCode::Char('g')), 20);
        assert!(handled);
    }
    assert_eq!(e.cursor, (0, 0));
}

// ── center_on_cursor (zz) ──

#[test]
fn editor_center_on_cursor_centers_view_around_cursor_row() {
    // cursor 50 行目で zz: scroll_offset = 50 - 20/2 = 40
    let mut e = editor_with_lines(100);
    e.cursor = (50, 0);
    e.scroll_offset = 50;
    Scrollable::center_on_cursor(&mut e, 20);
    assert_eq!(e.scroll_offset, 40);
}

#[test]
fn editor_center_on_cursor_clamps_at_zero_for_top_rows() {
    // cursor が先頭付近では saturating_sub で 0 にクランプ
    let mut e = editor_with_lines(100);
    e.cursor = (3, 0);
    e.scroll_offset = 0;
    Scrollable::center_on_cursor(&mut e, 20);
    assert_eq!(e.scroll_offset, 0);
}

#[test]
fn results_center_on_cursor_sets_view_offset_around_cursor() {
    let mut r = make_results(100);
    r.scroll_offset = 50; // フォーカス行 = 50
    Scrollable::center_on_cursor(&mut r, 20);
    // view_offset = 50 - 10 = 40
    assert_eq!(r.view_offset.get(), 40);
    // フォーカス行（cursor）は変えない
    assert_eq!(r.scroll_offset, 50);
}

#[test]
fn results_center_on_cursor_clamps_at_zero_for_top_rows() {
    let mut r = make_results(100);
    r.scroll_offset = 5;
    Scrollable::center_on_cursor(&mut r, 20);
    assert_eq!(r.view_offset.get(), 0);
}

#[test]
fn schema_center_on_cursor_sets_view_offset_around_cursor() {
    let mut s = make_schema(100);
    s.cursor = 60;
    Scrollable::center_on_cursor(&mut s, 20);
    assert_eq!(s.scroll_offset.get(), 50);
}

#[test]
fn schema_center_on_cursor_clamps_at_zero_for_top_items() {
    let mut s = make_schema(100);
    s.cursor = 4;
    Scrollable::center_on_cursor(&mut s, 20);
    assert_eq!(s.scroll_offset.get(), 0);
}

// ── zz チョード（App レベル） ──

fn z_key() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE)
}

#[test]
fn first_z_press_sets_pending_z_without_centering() {
    let mut app = test_app();
    app.mode = AppMode::Normal;
    app.active_panel = Panel::Editor;
    // Editor を Normal モードに
    let idx = app.active_tab;
    app.tabs[idx].editor.mode = EditorMode::Normal;

    assert!(!app.pending_z);
    let _ = app.handle_key(z_key());
    assert!(app.pending_z, "1 回目の z で pending_z が立つ");
}

#[test]
fn second_z_press_triggers_zz_and_resets_pending() {
    // Editor: 50 行のテキスト、cursor (50,0)、scroll_offset=50 → zz で 40 になる
    let mut app = test_app();
    app.mode = AppMode::Normal;
    app.active_panel = Panel::Editor;
    let idx = app.active_tab;
    app.tabs[idx].editor.mode = EditorMode::Normal;
    app.tabs[idx].editor.set_content(&(0..100).map(|i| format!("l{}", i)).collect::<Vec<_>>().join("\n"));
    app.tabs[idx].editor.cursor = (50, 0);
    app.tabs[idx].editor.scroll_offset = 50;

    let _ = app.handle_key(z_key());
    assert!(app.pending_z);
    let _ = app.handle_key(z_key());

    assert!(!app.pending_z, "zz 完了で pending_z はリセット");
    assert_eq!(app.tabs[app.active_tab].editor.scroll_offset, 40);
}

#[test]
fn other_key_between_z_resets_chord() {
    let mut app = test_app();
    app.mode = AppMode::Normal;
    app.active_panel = Panel::Editor;
    let idx = app.active_tab;
    app.tabs[idx].editor.mode = EditorMode::Normal;
    app.tabs[idx].editor.set_content(&(0..100).map(|i| format!("l{}", i)).collect::<Vec<_>>().join("\n"));
    app.tabs[idx].editor.cursor = (50, 0);
    app.tabs[idx].editor.scroll_offset = 50;

    let _ = app.handle_key(z_key());
    assert!(app.pending_z);
    // 別のキー (j) を挟むとチョードがキャンセルされる
    let _ = app.handle_key(key(KeyCode::Char('j')));
    assert!(!app.pending_z);
    // 次の z は再び 1 回目扱い → センタリングは起きない
    let _ = app.handle_key(z_key());
    assert!(app.pending_z);
    assert_eq!(app.tabs[app.active_tab].editor.scroll_offset, 50, "z 1 回ではセンタリングしない");
}

#[test]
fn zz_in_editor_insert_mode_inserts_z_instead_of_centering() {
    let mut app = test_app();
    app.mode = AppMode::Normal;
    app.active_panel = Panel::Editor;
    let idx = app.active_tab;
    app.tabs[idx].editor.set_content("");
    app.tabs[idx].editor.enter_insert();

    let _ = app.handle_key(z_key());
    let _ = app.handle_key(z_key());
    // Insert モードでは z は通常文字として挿入される
    assert_eq!(app.tabs[app.active_tab].editor.lines.first().map(|s| s.as_str()), Some("zz"));
    assert!(!app.pending_z);
}

#[test]
fn zz_works_in_results_pane() {
    let mut app = test_app();
    app.mode = AppMode::Normal;
    app.active_panel = Panel::Results;
    let idx = app.active_tab;
    app.tabs[idx].results = make_results(100);
    app.tabs[idx].results.scroll_offset = 60;

    let _ = app.handle_key(z_key());
    let _ = app.handle_key(z_key());
    assert_eq!(app.tabs[app.active_tab].results.view_offset.get(), 50);
    assert_eq!(app.tabs[app.active_tab].results.scroll_offset, 60);
}

#[test]
fn zz_works_in_schema_pane() {
    let mut app = test_app();
    app.mode = AppMode::Normal;
    app.active_panel = Panel::Schema;
    app.schema = make_schema(100);
    app.schema.cursor = 70;

    let _ = app.handle_key(z_key());
    let _ = app.handle_key(z_key());
    assert_eq!(app.schema.scroll_offset.get(), 60);
}

#[test]
fn pending_z_resets_on_mode_change() {
    let mut app = test_app();
    app.mode = AppMode::Normal;
    app.active_panel = Panel::Editor;
    let idx = app.active_tab;
    app.tabs[idx].editor.mode = EditorMode::Normal;

    let _ = app.handle_key(z_key());
    assert!(app.pending_z);

    // モードを切り替えた直後にキーを受けると pending_z はリセットされる
    app.mode = AppMode::Help;
    let _ = app.handle_key(key(KeyCode::Esc));
    assert!(!app.pending_z);
}

// ── New Connection Wizard でのペースト ──

#[test]
fn paste_into_new_conn_wizard_appends_to_text_field() {
    let mut app = test_app();
    app.mode = AppMode::NewConnectionWizard;
    app.new_conn_form = NewConnectionForm::new();
    // name フィールド（cursor=2 が name 行）にカーソルを合わせる
    app.new_conn_form.cursor = 2;

    let _ = app.handle_paste("my-db".to_string());

    assert_eq!(app.new_conn_form.get("name"), "my-db");
}

#[test]
fn paste_into_new_conn_wizard_strips_control_chars() {
    let mut app = test_app();
    app.mode = AppMode::NewConnectionWizard;
    app.new_conn_form = NewConnectionForm::new();
    app.new_conn_form.cursor = 2; // name

    // 改行・タブ等を含む文字列を貼り付け
    let _ = app.handle_paste("foo\nbar\tbaz\r\n".to_string());

    // 制御文字は除去された結果が結合される
    assert_eq!(app.new_conn_form.get("name"), "foobarbaz");
}

#[test]
fn paste_on_type_row_is_ignored() {
    let mut app = test_app();
    app.mode = AppMode::NewConnectionWizard;
    app.new_conn_form = NewConnectionForm::new();
    // cursor=0 は type 選択行（特殊行）→ ペースト無効
    app.new_conn_form.cursor = 0;

    let _ = app.handle_paste("noise".to_string());

    // どのフィールドにも書き込まれていないこと
    assert!(app.new_conn_form.get("name").is_empty());
}

#[test]
fn paste_on_db_type_row_is_ignored() {
    let mut app = test_app();
    app.mode = AppMode::NewConnectionWizard;
    app.new_conn_form = NewConnectionForm::new();
    // cursor=1 は db_type 選択行（特殊行）→ ペースト無効
    app.new_conn_form.cursor = 1;

    let _ = app.handle_paste("noise".to_string());

    assert!(app.new_conn_form.get("name").is_empty());
}

#[test]
fn paste_on_readonly_toggle_is_ignored() {
    let mut app = test_app();
    app.mode = AppMode::NewConnectionWizard;
    app.new_conn_form = NewConnectionForm::new();
    // Direct フォームでは末尾フィールドが readonly。is_current_bool_toggle が true な行は無効
    let total = app.new_conn_form.fields.len();
    app.new_conn_form.cursor = 2 + total - 1; // readonly 行
    assert!(app.new_conn_form.is_current_bool_toggle());

    let prev = app.new_conn_form.get("readonly").to_string();
    let _ = app.handle_paste("true".to_string());

    assert_eq!(app.new_conn_form.get("readonly"), prev);
}

#[test]
fn paste_into_export_path_input_appends() {
    let mut app = test_app();
    app.mode = AppMode::ExportPathInput;
    app.export_path_input.clear();

    let _ = app.handle_paste("/tmp/out.csv\n".to_string());

    assert_eq!(app.export_path_input, "/tmp/out.csv");
}

// ── 接続ピッカー: カーソルを動かして Esc で戻った後の接続先 ──

fn sqlite_conn(name: &str, path: &str, readonly: bool) -> ConnectionConfig {
    ConnectionConfig::Sqlite(crate::config::connections::SqliteConfig {
        name: name.to_string(),
        label: None,
        readonly,
        path: path.to_string(),
    })
}

#[tokio::test]
async fn picker_esc_keeps_query_target_on_active_connection() {
    // A は開ける DB、B は開けない DB。実行先が B にずれるとクエリが失敗する
    let conn_a = sqlite_conn("a", ":memory:", false);
    let conn_b = sqlite_conn("b", "/nonexistent-lazydb-test/b.db", true);
    let (tx, mut rx) = mpsc::channel(10);
    let connections_path = PathBuf::from("/nonexistent-lazydb-test/connections.yml");
    let mut app = App::new(
        vec![conn_a, conn_b],
        connections_path,
        AppConfig::default(),
        tx,
    );

    // A に接続 → Ctrl+C でピッカー → j で B にカーソル → Esc で戻る
    let _ = app.handle_key(key(KeyCode::Enter));
    let _ = app.handle_key(ctrl_key('c'));
    let _ = app.handle_key(key(KeyCode::Char('j')));
    let _ = app.handle_key(key(KeyCode::Esc));
    assert!(matches!(app.mode, AppMode::Normal));

    let idx = app.active_tab;
    app.tabs[idx].editor.set_content("SELECT 1");
    let _ = app.handle_key(ctrl_key('e'));

    let result = loop {
        match tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv()).await {
            Ok(Some(AppEvent::QueryCompleted(result, ..))) => break result,
            // A への接続時に発行された TablesLoaded は読み飛ばす
            Ok(Some(_)) => continue,
            Ok(None) => panic!("イベントチャネルが閉じた"),
            Err(_) => panic!("QueryCompleted が届かない"),
        }
    };
    assert!(result.is_ok(), "接続 A で実行されていない: {:?}", result.err());
}

// ── 接続ピッカー: password: prompt は TUI で入力を求めずにエラーにする ──

#[test]
fn picker_rejects_prompt_password_without_connecting() {
    let conn = ConnectionConfig::Direct(crate::config::connections::DirectConfig {
        name: "pg".to_string(),
        label: None,
        readonly: false,
        db_type: DbType::Postgresql,
        host: "127.0.0.1".to_string(),
        port: 5432,
        database: "x".to_string(),
        user: "x".to_string(),
        password: Some("prompt".to_string()),
    });
    let (tx, _rx) = mpsc::channel(10);
    let connections_path = PathBuf::from("/nonexistent-lazydb-test/connections.yml");
    let mut app = App::new(vec![conn], connections_path, AppConfig::default(), tx);

    // 入力を求めにいくと、端末があれば入力待ちで止まり、無ければ入力失敗のエラーになる
    let _ = app.handle_key(key(KeyCode::Enter));

    assert!(matches!(app.mode, AppMode::ConnectionPicker));
    assert!(app.active_connection.is_none());
    let status = app.status_message.unwrap_or_default();
    assert!(status.contains("keychain:pg"), "status: {status}");
}

// ── トランザクション制御文: readonly でない接続でも実行前に拒否する ──

#[tokio::test]
async fn begin_is_rejected_on_writable_connection() {
    let (tx, _rx) = mpsc::channel(10);
    let connections_path = PathBuf::from("/nonexistent-lazydb-test/connections.yml");
    let mut app = App::new(
        vec![sqlite_conn("a", ":memory:", false)],
        connections_path,
        AppConfig::default(),
        tx,
    );
    let _ = app.handle_key(key(KeyCode::Enter));

    let idx = app.active_tab;
    app.tabs[idx].editor.set_content("BEGIN");
    let _ = app.handle_key(ctrl_key('e'));

    assert!(!app.tabs[idx].editor.executing, "BEGIN が実行された");
    let status = app.status_message.unwrap_or_default();
    assert!(
        status.contains("トランザクションを維持できません"),
        "status: {status}"
    );
}

// ── 接続の保存先: --connections で読み込んだファイルに書き戻す ──

#[tokio::test]
async fn wizard_save_writes_back_to_loaded_connections_file() {
    use crate::config::connections::load_connections;

    // デフォルト以外の接続設定ファイルを読み込んだ状態を作る
    let dir = std::env::temp_dir().join(format!("lazydb_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("other.yml");
    // 複製の保存で接続が始まるので、開けない DB にしておく（ファイルを作らない）
    std::fs::write(
        &path,
        "- type: sqlite\n  name: a\n  path: /nonexistent-lazydb-test/a.db\n",
    )
    .unwrap();
    let (tx, _rx) = mpsc::channel(10);
    let mut app = App::new(
        load_connections(&path).unwrap(),
        path.clone(),
        AppConfig::default(),
        tx,
    );

    // e で a を a2 に改名して保存（全件の書き直し）→ d で a2 を複製して保存（追記）
    let _ = app.handle_key(key(KeyCode::Char('e')));
    app.new_conn_form.cursor = 2; // name 行
    let _ = app.handle_key(key(KeyCode::Char('2')));
    let _ = app.handle_key(key(KeyCode::Enter));
    let _ = app.handle_key(key(KeyCode::Char('d')));
    app.new_conn_form.cursor = 2;
    let _ = app.handle_key(key(KeyCode::Enter));

    let saved = load_connections(&path);
    let _ = std::fs::remove_dir_all(&dir);
    let saved = saved.unwrap();
    let names: Vec<&str> = saved.iter().map(|c| c.name()).collect();
    assert_eq!(names, ["a2", "a2-copy"], "status: {:?}", app.status_message);
}

// ── 接続ウィザード: キーチェーンには、検証と保存に成功してから書き込む ──

thread_local! {
    /// テスト用のキーチェーン書き込み関数が受け取った (接続名, パスワード)
    static KEYCHAIN_WRITES: std::cell::RefCell<Vec<(String, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// 実際のキーチェーンには書かず、呼び出しを記録する
fn record_keychain_write(name: &str, password: &str) -> Result<()> {
    KEYCHAIN_WRITES.with(|w| w.borrow_mut().push((name.to_string(), password.to_string())));
    Ok(())
}

fn recorded_keychain_writes() -> Vec<(String, String)> {
    KEYCHAIN_WRITES.with(|w| w.borrow().clone())
}

/// キーチェーン書き込みを記録用の関数に差し替え、記録を空にする
fn use_recording_keychain(app: &mut App) {
    KEYCHAIN_WRITES.with(|w| w.borrow_mut().clear());
    app.keychain_writer = record_keychain_write;
}

/// 新規接続ウィザードにフォームの値を入れて、Enter で保存する
fn submit_new_connection(app: &mut App, conn_type: ConnFormType, values: &[(&str, &str)]) {
    use_recording_keychain(app);
    app.mode = AppMode::NewConnectionWizard;
    app.new_conn_form = NewConnectionForm::new();
    app.new_conn_form.conn_type = conn_type;
    app.new_conn_form.rebuild_fields();
    for (field, value) in values {
        app.new_conn_form.set_field(field, value);
    }
    app.new_conn_form.cursor = 2; // name 行
    let _ = app.handle_key(key(KeyCode::Enter));
}

#[test]
fn wizard_validation_error_does_not_write_keychain() {
    let mut app = test_app();

    // SSH の ssh_host が空のまま、パスワードを入れて保存する
    submit_new_connection(
        &mut app,
        ConnFormType::Ssh,
        &[("name", "x"), ("database", "db"), ("password", "secret")],
    );

    let status = app.status_message.clone().unwrap_or_default();
    assert!(status.contains("ssh_host は必須です"), "status: {status}");
    assert!(recorded_keychain_writes().is_empty());
}

#[test]
fn wizard_save_failure_does_not_write_keychain() {
    // test_app の保存先は書き込めないので、接続設定ファイルへの保存に失敗する
    let mut app = test_app();

    submit_new_connection(
        &mut app,
        ConnFormType::Direct,
        &[("name", "x"), ("database", "db"), ("password", "secret")],
    );

    let status = app.status_message.clone().unwrap_or_default();
    assert!(status.contains("保存エラー"), "status: {status}");
    assert!(recorded_keychain_writes().is_empty());
}

#[tokio::test]
async fn wizard_rejects_new_connection_with_existing_name() {
    use crate::config::connections::load_connections;

    // 重複を見逃すと接続が始まってキーチェーンを読みにいくので、実在しえない名前にする
    let name = "lazydb-test-issue29-dup";
    let dir = std::env::temp_dir().join(format!("lazydb_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("connections.yml");
    std::fs::write(
        &path,
        format!("- type: sqlite\n  name: {name}\n  path: /nonexistent-lazydb-test/a.db\n"),
    )
    .unwrap();
    let (tx, _rx) = mpsc::channel(10);
    let mut app = App::new(
        load_connections(&path).unwrap(),
        path.clone(),
        AppConfig::default(),
        tx,
    );

    submit_new_connection(
        &mut app,
        ConnFormType::Direct,
        &[("name", name), ("database", "db"), ("password", "secret")],
    );

    let saved = load_connections(&path);
    let _ = std::fs::remove_dir_all(&dir);
    let saved = saved.unwrap();
    assert_eq!(saved.len(), 1, "status: {:?}", app.status_message);
    assert_eq!(app.connections.len(), 1);
    assert!(recorded_keychain_writes().is_empty());
    assert!(matches!(app.mode, AppMode::NewConnectionWizard));
    let status = app.status_message.clone().unwrap_or_default();
    assert!(status.contains("同じ名前の接続"), "status: {status}");
}

#[test]
fn wizard_edit_writes_password_to_keychain_after_saving() {
    use crate::config::connections::load_connections;

    let dir = std::env::temp_dir().join(format!("lazydb_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("connections.yml");
    std::fs::write(
        &path,
        "- type: direct\n  name: pg\n  host: 127.0.0.1\n  database: x\n  user: x\n",
    )
    .unwrap();
    let (tx, _rx) = mpsc::channel(10);
    let mut app = App::new(
        load_connections(&path).unwrap(),
        path.clone(),
        AppConfig::default(),
        tx,
    );
    use_recording_keychain(&mut app);

    // e で pg を開き、パスワードだけ入れて保存する
    let _ = app.handle_key(key(KeyCode::Char('e')));
    app.new_conn_form.set_field("password", "secret");
    let _ = app.handle_key(key(KeyCode::Enter));

    let saved = load_connections(&path);
    let _ = std::fs::remove_dir_all(&dir);
    let saved = saved.unwrap();
    assert_eq!(
        recorded_keychain_writes(),
        vec![("pg".to_string(), "secret".to_string())],
        "status: {:?}",
        app.status_message
    );
    assert_eq!(saved[0].password_field(), Some("keychain:pg"));
}

// ── 履歴ピッカー: 狭い端末でも描画できる ──

#[test]
fn history_picker_renders_in_narrow_terminal_without_panic() {
    use ratatui::{backend::TestBackend, Terminal};

    let mut app = test_app();
    app.history_entries = vec![HistoryEntry {
        id: "1".to_string(),
        query: "SELECT 1".to_string(),
        connection: "mem".to_string(),
        executed_at: chrono::Utc::now(),
        rows: 1,
        duration_ms: 0,
    }];

    // 40 桁だとポップアップの内側は 26 桁になり、プレビュー幅の計算（- 30 / - 28）を下回る
    let mut terminal = Terminal::new(TestBackend::new(40, 20)).unwrap();
    terminal
        .draw(|f| picker::render_history(f, &app, f.area()))
        .unwrap();

    let screen: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(screen.contains("[mem]"), "screen: {screen}");
}

// ── 新規接続フォーム: password の伏せ字は文字数ぶん ──

#[test]
fn new_conn_form_masks_cjk_password_one_star_per_char() {
    use ratatui::{backend::TestBackend, Terminal};

    let mut app = test_app();
    app.mode = AppMode::NewConnectionWizard;
    app.new_conn_form = NewConnectionForm::new();
    let password = app
        .new_conn_form
        .fields
        .iter_mut()
        .find(|(label, _)| *label == "password")
        .expect("Direct / PostgreSQL のフォームには password 欄がある");
    password.1 = "あいう".to_string();

    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|f| picker::render_new_connection(f, &app, f.area()))
        .unwrap();

    let screen: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        screen.contains("password          *** "),
        "screen: {screen}"
    );
}

// ── 起動時の通知: セッションを退避したことを最初のキー入力までフッターに出す ──

#[test]
fn startup_notice_stays_in_footer_until_first_key() {
    use ratatui::{backend::TestBackend, Terminal};
    use unicode_width::UnicodeWidthStr;

    // 画面全体を 120 桁で描画し、最下行（フッター）を返す。全角文字の後ろの継続セルは読み飛ばす
    fn footer(app: &mut App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|f| render(f, app)).unwrap();
        let buf = terminal.backend().buffer();
        let y = buf.area.height - 1;
        let mut line = String::new();
        let mut x = 0;
        while x < buf.area.width {
            let symbol = buf[(x, y)].symbol();
            line.push_str(symbol);
            x += symbol.width().max(1) as u16;
        }
        line
    }

    let mut app = test_app();
    app.apply_loaded_session(LoadOutcome {
        state: SessionState::default(),
        recovery: Some(crate::session::Recovery {
            path: PathBuf::from("/data/lazydb/session.json"),
            cause: "key must be a string at line 1 column 2".to_string(),
            moved_to: Ok(PathBuf::from("/data/lazydb/session.json.corrupt.1700000000")),
        }),
    });
    // 自動接続やテーブル取得で status_message が上書きされても、通知は残る
    app.status_message = Some("3 テーブルを取得しました".to_string());

    // 120 桁でも serde のパースエラーが行・列まで読める
    let before = footer(&mut app);
    assert!(
        before.contains(
            "session.json を session.json.corrupt.1700000000 に退避: key must be a string at line 1 column 2"
        ),
        "footer: {before}"
    );

    let _ = app.handle_event(AppEvent::Key(key(KeyCode::Char('j'))));

    let after = footer(&mut app);
    assert!(after.contains("3 テーブルを取得しました"), "footer: {after}");
    assert!(!after.contains("session.json.corrupt"), "footer: {after}");
}

// ── メインループ: エラーで抜けてもセッションを保存する ──

/// 描画だけが失敗するバックエンド。stdout に書けなくなった端末（EPIPE 等）の代わりに使う
struct DrawFailsBackend(ratatui::backend::TestBackend);

impl ratatui::backend::Backend for DrawFailsBackend {
    fn draw<'a, I>(&mut self, _content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a ratatui::buffer::Cell)>,
    {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }
    fn hide_cursor(&mut self) -> io::Result<()> {
        self.0.hide_cursor()
    }
    fn show_cursor(&mut self) -> io::Result<()> {
        self.0.show_cursor()
    }
    fn get_cursor_position(&mut self) -> io::Result<ratatui::layout::Position> {
        self.0.get_cursor_position()
    }
    fn set_cursor_position<P: Into<ratatui::layout::Position>>(
        &mut self,
        position: P,
    ) -> io::Result<()> {
        self.0.set_cursor_position(position)
    }
    fn clear(&mut self) -> io::Result<()> {
        self.0.clear()
    }
    fn size(&self) -> io::Result<ratatui::layout::Size> {
        self.0.size()
    }
    fn window_size(&mut self) -> io::Result<ratatui::backend::WindowSize> {
        self.0.window_size()
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[tokio::test]
async fn main_loop_error_still_saves_session() {
    let dir = std::env::temp_dir().join(format!("lazydb_test_{}", uuid::Uuid::new_v4()));
    let store = crate::session::SessionStore::with_path(dir.join("session.json"));
    let (tx, mut rx) = mpsc::channel(10);
    let connections_path = PathBuf::from("/nonexistent-lazydb-test/connections.yml");
    let mut app = App::new(
        vec![sqlite_conn("a", ":memory:", false)],
        connections_path,
        AppConfig::default(),
        tx,
    );
    let _ = app.handle_key(key(KeyCode::Enter));
    let idx = app.active_tab;
    app.tabs[idx].editor.set_content("SELECT 'b14'");

    let backend = DrawFailsBackend(ratatui::backend::TestBackend::new(80, 24));
    let mut terminal = Terminal::new(backend).unwrap();
    let result = run_main_loop_and_save(&mut terminal, &mut app, &mut rx, &store).await;

    let saved = store.load().state;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(result.is_err(), "描画の失敗がエラーとして返っていない");
    let session = saved
        .get("a")
        .expect("接続 a のセッションが保存されていない");
    assert_eq!(session.tabs[0].content, "SELECT 'b14'");
}

// ── 接続の開始: ウィザード保存・改名でもタブの退避先が接続とずれない ──

/// 接続 a だけを書いた接続設定ファイルを一時ディレクトリに作り、それを読み込んだ App を返す。
/// a は開けない DB にしておく（接続を始めても DB ファイルを作らない）
fn app_with_connections_file() -> (App, PathBuf) {
    use crate::config::connections::load_connections;

    let dir = std::env::temp_dir().join(format!("lazydb_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("connections.yml");
    std::fs::write(
        &path,
        "- type: sqlite\n  name: a\n  path: /nonexistent-lazydb-test/a.db\n",
    )
    .unwrap();
    let (tx, _rx) = mpsc::channel(10);
    let app = App::new(
        load_connections(&path).unwrap(),
        path,
        AppConfig::default(),
        tx,
    );
    (app, dir)
}

#[tokio::test]
async fn wizard_save_stashes_previous_connection_tabs() {
    let (mut app, dir) = app_with_connections_file();

    // a に接続してクエリを書く → ピッカーで a を複製して保存（a-copy に接続する）
    let _ = app.handle_key(key(KeyCode::Enter));
    let idx = app.active_tab;
    app.tabs[idx].editor.set_content("SELECT 'a'");
    let _ = app.handle_key(ctrl_key('c'));
    let _ = app.handle_key(key(KeyCode::Char('d')));
    app.new_conn_form.cursor = 2; // name 行
    let _ = app.handle_key(key(KeyCode::Enter));
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(
        app.active_connection.as_ref().map(|c| c.name.as_str()),
        Some("a-copy"),
        "status: {:?}",
        app.status_message
    );
    // a のタブは a に退避され、a-copy は空のタブで始まる
    let stashed = app.session_state.get("a").expect("a のタブが退避されていない");
    assert_eq!(stashed.tabs[0].content, "SELECT 'a'");
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].editor.lines, vec![String::new()]);
}

#[tokio::test]
async fn renaming_active_connection_keeps_its_tabs() {
    let (mut app, dir) = app_with_connections_file();

    // a に接続してクエリを書く → ピッカーで a を a2 に改名して保存 → a2 に接続
    let _ = app.handle_key(key(KeyCode::Enter));
    let idx = app.active_tab;
    app.tabs[idx].editor.set_content("SELECT 'a'");
    let _ = app.handle_key(ctrl_key('c'));
    let _ = app.handle_key(key(KeyCode::Char('e')));
    app.new_conn_form.cursor = 2; // name 行
    let _ = app.handle_key(key(KeyCode::Char('2')));
    let _ = app.handle_key(key(KeyCode::Enter));
    let _ = app.handle_key(key(KeyCode::Enter));
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(
        app.active_connection.as_ref().map(|c| c.name.as_str()),
        Some("a2"),
        "status: {:?}",
        app.status_message
    );
    let idx = app.active_tab;
    assert_eq!(app.tabs[idx].editor.lines, vec!["SELECT 'a'".to_string()]);
    assert!(app.session_state.get("a").is_none(), "旧名にタブが退避された");
}

// ── 接続の世代: 切り替え前の接続が出したイベントは捨てる ──

/// 接続 a に 2 回接続した（同じ接続の選び直しで世代を 1 → 2 に進めた）App を返す
fn app_reconnected_twice() -> App {
    let (tx, _rx) = mpsc::channel(10);
    let connections_path = PathBuf::from("/nonexistent-lazydb-test/connections.yml");
    let mut app = App::new(
        vec![sqlite_conn("a", "/nonexistent-lazydb-test/a.db", false)],
        connections_path,
        AppConfig::default(),
        tx,
    );
    let _ = app.handle_key(key(KeyCode::Enter));
    let _ = app.handle_key(ctrl_key('c'));
    let _ = app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.active_connection.as_ref().map(|c| c.generation), Some(2));
    app
}

fn tables(names: &[&str]) -> Result<Vec<TableInfo>> {
    Ok(names
        .iter()
        .map(|n| TableInfo {
            name: n.to_string(),
        })
        .collect())
}

#[tokio::test]
async fn tables_loaded_from_previous_generation_is_discarded() {
    let mut app = app_reconnected_twice();

    let _ = app.handle_event(AppEvent::TablesLoaded(tables(&["old"]), 1));
    assert!(app.schema.tables.is_empty());
    assert!(app.schema.loading, "古い結果で読み込み中の表示が消えた");

    let _ = app.handle_event(AppEvent::TablesLoaded(tables(&["new"]), 2));
    let names: Vec<&str> = app.schema.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["new"]);
}

#[tokio::test]
async fn columns_loaded_from_previous_generation_is_discarded() {
    let mut app = app_reconnected_twice();
    let _ = app.handle_event(AppEvent::TablesLoaded(tables(&["t"]), 2));
    app.schema.tables[0].columns_loading = true;
    let columns = || {
        Ok(vec![ColumnInfo {
            name: "id".to_string(),
            col_type: "INTEGER".to_string(),
            is_primary_key: true,
        }])
    };

    let _ = app.handle_event(AppEvent::ColumnsLoaded("t".to_string(), columns(), 1));
    assert!(!app.schema.tables[0].columns_loaded);

    let _ = app.handle_event(AppEvent::ColumnsLoaded("t".to_string(), columns(), 2));
    assert!(app.schema.tables[0].columns_loaded);
}

#[tokio::test]
async fn query_completed_from_previous_generation_is_discarded() {
    let mut app = app_reconnected_twice();
    let tab_id = app.tabs[app.active_tab].id;
    let failed = |msg: &str| Err(anyhow::anyhow!(msg.to_string()));

    let _ = app.handle_event(AppEvent::QueryCompleted(failed("old"), false, "SELECT 1".to_string(), tab_id, 1));
    assert!(matches!(app.tabs[app.active_tab].results.status, results::ResultStatus::Empty));

    let _ = app.handle_event(AppEvent::QueryCompleted(failed("new"), false, "SELECT 1".to_string(), tab_id, 2));
    assert!(matches!(
        &app.tabs[app.active_tab].results.status,
        results::ResultStatus::Error(msg) if msg == "new"
    ));
}

#[tokio::test]
async fn query_completed_shows_history_save_error_in_status() {
    let mut app = app_reconnected_twice();
    let tab_id = app.tabs[app.active_tab].id;
    // 読み込めない（不正な UTF-8 の）履歴ファイルに差し替える。実ユーザーの履歴には書き込まない
    let dir = std::env::temp_dir().join(format!("lazydb_test_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("history.ndjson");
    std::fs::write(&path, [0xff, 0xfe, b'\n']).unwrap();
    app.history_store = HistoryStore::with_path(path.clone());
    let qr = QueryResult {
        columns: vec!["a".to_string()],
        rows: vec![vec![Some("1".to_string())]],
        duration_ms: 5,
    };

    let _ = app.handle_event(AppEvent::QueryCompleted(Ok(qr), false, "SELECT 1".to_string(), tab_id, 2));

    let expected = format!(
        "1 rows  (0.005s)  履歴に保存できません: stream did not contain valid UTF-8 ({})",
        path.display()
    );
    assert_eq!(app.status_message, Some(expected));
}

#[tokio::test]
async fn tunnel_ready_from_previous_generation_is_killed() {
    let mut app = app_reconnected_twice();
    let child = tokio::process::Command::new("sleep")
        .arg("30")
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let pid = child.id().unwrap().to_string();
    let tunnel = Tunnel::Ssh(crate::tunnel::ssh::SshTunnel::from_child(child));
    let conn = sqlite_conn("a", "/nonexistent-lazydb-test/a.db", false);
    let status_before = app.status_message.clone();

    let _ = app.handle_event(AppEvent::TunnelReady(Box::new((Ok(tunnel), conn)), 1));

    assert!(app.active_tunnel.is_none(), "古いトンネルが使われた");
    assert_eq!(app.status_message, status_before);
    // 止めるのはバックグラウンドなので、プロセスが消えるまで待つ（kill -0 は残っていれば成功する）
    let mut alive = true;
    for _ in 0..50 {
        alive = std::process::Command::new("kill")
            .args(["-0", &pid])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        if !alive {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(!alive, "古いトンネルのプロセスが止まっていない");
}

#[tokio::test]
async fn tunnel_error_from_previous_generation_is_ignored() {
    let mut app = app_reconnected_twice();
    let conn = sqlite_conn("a", "/nonexistent-lazydb-test/a.db", false);
    let status_before = app.status_message.clone();

    let _ = app.handle_event(AppEvent::TunnelReady(
        Box::new((Err(anyhow::anyhow!("old")), conn)),
        1,
    ));

    assert_eq!(app.status_message, status_before);
    assert!(app.schema.loading, "古いエラーで読み込み中の表示が消えた");
}

#[tokio::test]
async fn reselecting_connection_clears_executing_flag() {
    let (tx, _rx) = mpsc::channel(10);
    let connections_path = PathBuf::from("/nonexistent-lazydb-test/connections.yml");
    let mut app = App::new(
        vec![sqlite_conn("a", "/nonexistent-lazydb-test/a.db", false)],
        connections_path,
        AppConfig::default(),
        tx,
    );
    let _ = app.handle_key(key(KeyCode::Enter));
    // クエリの実行中に、同じ接続を選び直す。実行中のクエリの結果は世代が古くなって捨てられる
    let idx = app.active_tab;
    app.tabs[idx].editor.executing = true;
    let _ = app.handle_key(ctrl_key('c'));
    let _ = app.handle_key(key(KeyCode::Enter));

    assert!(!app.tabs[idx].editor.executing, "実行中のまま残り、次のクエリを実行できない");
}
