use std::cell::Cell;

use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

use crate::theme::Theme;

use super::DialogClickMap;

pub struct HelpDialog {
    open: bool,
    click_map: DialogClickMap,
    /// Paragraph の先頭行からのオフセット。
    scroll_offset: u16,
    /// 直近の render で算出したスクロール上限（全行数 - 表示行数）。
    max_scroll: Cell<u16>,
}

impl HelpDialog {
    pub fn new() -> Self {
        Self {
            open: false,
            click_map: DialogClickMap::default(),
            scroll_offset: 0,
            max_scroll: Cell::new(0),
        }
    }

    pub fn open(&mut self) {
        self.open = true;
        self.scroll_offset = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// スクロール位置を先頭に戻す（`open()` でも呼ばれる）。
    pub fn reset_scroll(&mut self) {
        self.scroll_offset = 0;
    }

    /// 現在のスクロール位置（行オフセット）。
    pub fn scroll_offset(&self) -> u16 {
        self.scroll_offset
    }

    /// 表示範囲を 1 行上へ移動する。
    pub fn scroll_up(&mut self) {
        self.scroll_offset = self.scroll_offset.saturating_sub(1);
    }

    /// 表示範囲を 1 行下へ移動する。
    ///
    /// `max` は呼び出し側が渡す上限だが、実際に描画できる範囲は `render` が
    /// 行数と表示領域から算出するため、その上限を超えないよう更に丸める。
    pub fn scroll_down(&mut self, max: u16) {
        let limit = max.min(self.max_scroll.get());
        if self.scroll_offset < limit {
            self.scroll_offset += 1;
        }
    }

    /// Return `true` when the click landed on the dialog frame, so the app
    /// keeps the dialog open.
    pub fn handle_click(&self, col: u16, row: u16) -> bool {
        self.click_map.contains(col, row)
    }

    pub fn render(&self, frame: &mut Frame, area: Rect, theme: &Theme) {
        if !self.open {
            return;
        }

        // 80x24 では従来どおり高さ 22（内側 20 行）に収まる。小さい端末では
        // centered_rect がビューポートへクランプするため、ここでは表示行数と
        // コンテンツ行数からスクロール範囲を算出して末尾のセクションへ到達できるようにする。
        let dialog_area = centered_rect(74, 22, area);
        self.click_map.set_area(dialog_area);
        frame.render_widget(Clear, dialog_area);

        let block = Block::default()
            .title(Span::styled(
                " Help ",
                Style::default()
                    .fg(theme.primary)
                    .add_modifier(Modifier::BOLD),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(theme.border))
            .style(Style::default().bg(theme.background_panel));
        let inner = super::dialog_inner(block.inner(dialog_area));
        frame.render_widget(block, dialog_area);

        let layout = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(1), Constraint::Length(1)])
            .split(inner);

        let lines = vec![
            Line::from(Span::styled(
                "General",
                Style::default()
                    .fg(theme.primary)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from("  Ctrl+X then n/l/m/a/t/b/s/q/u/r  Commands"),
            Line::from("  Ctrl+P  Command palette | Ctrl+H  Help"),
            Line::from("  Ctrl+C / q  Exit TUI"),
            Line::from(""),
            Line::from(Span::styled(
                "Prompt",
                Style::default()
                    .fg(theme.primary)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from("  Enter  Submit | Ctrl+U  Clear prompt"),
            Line::from("  Ctrl+V  Paste from clipboard"),
            Line::from("  IME is not supported; paste Japanese with Ctrl+V"),
            Line::from("  Ctrl+Shift+C / Ctrl+Shift+X  Copy / cut prompt"),
            Line::from("  Alt+Up / Alt+Down  Prompt history"),
            Line::from(""),
            Line::from(Span::styled(
                "Dialogs",
                Style::default()
                    .fg(theme.primary)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from("  Ctrl+M  Models | Alt+V  Model variant"),
            Line::from("  Ctrl+T  Thinking | Alt+T  Tool details"),
            Line::from("  Ctrl+S  Sidebar | /agents  Agent list"),
            Line::from("  Command palette: sessions / theme / status / MCP"),
            Line::from("  Command palette -> Toggle appearance: dark / light"),
        ];

        let line_count = u16::try_from(lines.len()).unwrap_or(u16::MAX);
        let max_scroll = line_count.saturating_sub(layout[0].height);
        self.max_scroll.set(max_scroll);
        let scroll_offset = self.scroll_offset.min(max_scroll);

        frame.render_widget(
            Paragraph::new(lines)
                .style(Style::default().fg(theme.text))
                .scroll((scroll_offset, 0)),
            layout[0],
        );
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("Esc", Style::default().fg(theme.primary)),
                Span::styled(" close", Style::default().fg(theme.text_muted)),
            ])),
            layout[1],
        );
    }
}

impl Default for HelpDialog {
    fn default() -> Self {
        Self::new()
    }
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    super::centered_rect(width, height, area)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    /// TestBackend に描画し、バッファの文本内容を文字列として返すヘルパー。
    fn render_to_string(
        width: u16,
        height: u16,
        draw: impl for<'a> FnOnce(&mut Frame<'a>),
    ) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("TestBackend should initialize");
        terminal.draw(draw).expect("draw should succeed");

        // ratatui-core の Buffer は Display を実装しないため cell() で走査する。
        let buffer = terminal.backend().buffer();
        let area = buffer.area();
        let mut text = String::new();
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                text.push_str(buffer.cell((x, y)).map(|cell| cell.symbol()).unwrap_or(" "));
            }
            text.push('\n');
        }
        text
    }

    // --- new / Default ---

    #[test]
    fn new_starts_closed() {
        let dialog = HelpDialog::new();

        assert!(!dialog.is_open());
    }

    #[test]
    fn default_starts_closed() {
        let dialog = HelpDialog::default();

        assert!(!dialog.is_open());
    }

    // --- open / close / is_open ---

    #[test]
    fn open_sets_open_state() {
        let mut dialog = HelpDialog::new();
        assert!(!dialog.is_open());

        dialog.open();

        assert!(dialog.is_open());
    }

    #[test]
    fn close_clears_open_state() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        assert!(dialog.is_open());

        dialog.close();

        assert!(!dialog.is_open());
    }

    #[test]
    fn open_close_cycles_toggle_state() {
        let mut dialog = HelpDialog::new();

        for _ in 0..3 {
            dialog.open();
            assert!(dialog.is_open());
            dialog.close();
            assert!(!dialog.is_open());
        }
    }

    #[test]
    fn close_is_idempotent_from_new() {
        let mut dialog = HelpDialog::new();

        dialog.close();
        dialog.close();

        assert!(!dialog.is_open());
    }

    #[test]
    fn open_is_idempotent() {
        let mut dialog = HelpDialog::new();

        dialog.open();
        dialog.open();

        assert!(dialog.is_open());
    }

    // --- render ---

    #[test]
    fn render_when_closed_draws_nothing() {
        let dialog = HelpDialog::new();
        let theme = Theme::default();

        let text = render_to_string(80, 24, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 24), &theme);
        });

        assert!(
            text.trim().is_empty(),
            "closed help dialog must not draw any content"
        );
    }

    #[test]
    fn render_when_open_shows_help_sections_and_close_hint() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        let theme = Theme::default();

        let text = render_to_string(80, 24, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 24), &theme);
        });

        assert!(text.contains("Help"), "dialog title");
        assert!(text.contains("General"), "general section");
        assert!(text.contains("Ctrl+X"), "command list keybind");
        assert!(text.contains("Prompt"), "prompt section");
        assert!(text.contains("Esc"), "close hint key");
        assert!(text.contains("close"), "close hint label");
    }

    #[test]
    fn render_shows_view_toggle_and_variant_keybinds() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        let theme = Theme::default();

        let text = render_to_string(80, 24, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 24), &theme);
        });

        // R5: keybind.rs の割当（alt+v / ctrl+t / alt+t）と表示を一致させる。
        assert!(text.contains("Alt+V"), "variant cycle keybind");
        assert!(text.contains("Ctrl+T"), "toggle thinking keybind");
        assert!(text.contains("Alt+T"), "toggle tool details keybind");
    }

    #[test]
    fn render_explains_leader_sequence_and_ime_paste() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        let theme = Theme::default();

        let text = render_to_string(80, 24, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 24), &theme);
        });

        assert!(
            text.contains("Ctrl+X then n/l/m/a/t/b/s/q/u/r"),
            "leader keys must be spelled out in help"
        );
        assert!(
            text.contains("IME is not supported") && text.contains("Japanese with Ctrl+V"),
            "IME limitation and paste guidance must be visible"
        );
    }

    // --- 小端末対応（スクロール） ---

    #[test]
    fn render_at_80x24_keeps_original_layout() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        let theme = Theme::default();

        let text = render_to_string(80, 24, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 24), &theme);
        });
        let rows: Vec<&str> = text.lines().collect();

        assert_eq!(rows.len(), 24, "full viewport is rendered");
        assert!(
            rows[2].contains("General"),
            "content still starts on the first inner row at 80x24"
        );
        assert!(
            rows[21].contains("Esc") && rows[21].contains("close"),
            "close hint stays pinned on the last inner row at 80x24"
        );
        assert!(
            text.contains("Command palette -> Toggle appearance: dark / light"),
            "every original line is still drawn at 80x24"
        );
        assert_eq!(dialog.scroll_offset(), 0, "80x24 never scrolls by default");
    }

    #[test]
    fn small_terminal_can_scroll_to_tail_sections() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        let theme = Theme::default();

        let before = render_to_string(80, 20, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 20), &theme);
        });
        assert!(
            before.contains("Esc") && before.contains("close"),
            "close hint must be readable even before scrolling on a 20-row terminal"
        );
        assert!(
            !before.contains("Command palette -> Toggle appearance"),
            "tail line must be clipped before scrolling on a 20-row terminal"
        );

        for _ in 0..10 {
            dialog.scroll_down(50);
        }
        assert!(
            dialog.scroll_offset() > 0,
            "scroll must move on a short terminal"
        );

        let after = render_to_string(80, 20, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 20), &theme);
        });
        assert!(
            after.contains("Dialogs"),
            "Dialogs section must remain reachable after scrolling"
        );
        assert!(
            after.contains("Command palette -> Toggle appearance: dark / light"),
            "last help line must be readable after scrolling"
        );
        assert!(
            after.contains("Esc") && after.contains("close"),
            "close hint must stay readable on a short terminal"
        );
    }

    #[test]
    fn scroll_is_clamped_to_visible_range_and_reversible() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        let theme = Theme::default();

        let _ = render_to_string(80, 20, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 20), &theme);
        });
        for _ in 0..50 {
            dialog.scroll_down(50);
        }
        // 18 行のコンテンツに対し表示領域は 15 行なので上限は 3。
        assert_eq!(
            dialog.scroll_offset(),
            3,
            "scroll must stop at the last line"
        );

        dialog.scroll_up();
        assert_eq!(dialog.scroll_offset(), 2, "scroll_up moves back one line");

        dialog.reset_scroll();
        assert_eq!(dialog.scroll_offset(), 0, "reset_scroll returns to the top");
    }

    #[test]
    fn scroll_down_is_noop_when_all_lines_fit() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        let theme = Theme::default();

        let _ = render_to_string(80, 24, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 24), &theme);
        });
        for _ in 0..10 {
            dialog.scroll_down(50);
        }

        assert_eq!(
            dialog.scroll_offset(),
            0,
            "no scroll range when everything fits"
        );
    }

    #[test]
    fn open_resets_scroll_position() {
        let mut dialog = HelpDialog::new();
        dialog.open();
        let theme = Theme::default();

        let _ = render_to_string(80, 20, |frame| {
            dialog.render(frame, Rect::new(0, 0, 80, 20), &theme);
        });
        dialog.scroll_down(50);
        assert!(dialog.scroll_offset() > 0);

        dialog.close();
        dialog.open();

        assert_eq!(dialog.scroll_offset(), 0, "reopening starts at the top");
    }
}
