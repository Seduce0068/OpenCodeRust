use crossterm::event::{KeyCode, KeyModifiers};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const LEADER_TIMEOUT_MS: u64 = 2000;

pub struct LeaderKeyState {
    pub active: bool,
    pub start_time: Option<Instant>,
    pub leader_key: Option<KeyCode>,
}

impl LeaderKeyState {
    pub fn new() -> Self {
        Self {
            active: false,
            start_time: None,
            leader_key: None,
        }
    }

    pub fn start(&mut self, key: KeyCode) {
        self.active = true;
        self.start_time = Some(Instant::now());
        self.leader_key = Some(key);
    }

    pub fn check_timeout(&mut self) -> bool {
        if let Some(start) = self.start_time {
            if start.elapsed() > Duration::from_millis(LEADER_TIMEOUT_MS) {
                self.reset();
                return true;
            }
        }
        false
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.start_time = None;
        self.leader_key = None;
    }
}

impl Default for LeaderKeyState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Keybind {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl Keybind {
    pub fn new(code: KeyCode, modifiers: KeyModifiers) -> Self {
        Self { code, modifiers }
    }

    pub fn key(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: KeyModifiers::empty(),
        }
    }

    pub fn ctrl(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: KeyModifiers::CONTROL,
        }
    }

    pub fn alt(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: KeyModifiers::ALT,
        }
    }

    pub fn shift(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: KeyModifiers::SHIFT,
        }
    }

    pub fn ctrl_shift(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        }
    }

    /// 設定ファイル上のキーバインド文字列 (例: `"ctrl+s"`, `"alt+enter"`, `"shift+tab"`, `"f2"`)
    /// を [`Keybind`] へ変換する。
    ///
    /// カンマ区切りで複数候補が書かれている場合は先頭の非空要素を使う。
    /// `"none"` は無効化を表すため `Ok(None)` を返す。`<leader>` 形式は単一キー未対応のため
    /// `Err` を返し、呼び出し側で warn のうえ既存バインドを維持する。
    pub fn parse_spec(spec: &str) -> Result<Option<Self>, String> {
        let first = spec
            .split(',')
            .map(str::trim)
            .find(|part| !part.is_empty())
            .ok_or_else(|| "empty keybind specification".to_string())?;

        if first.eq_ignore_ascii_case("none") {
            return Ok(None);
        }
        if first.to_ascii_lowercase().contains("<leader>") {
            return Err("leader sequence is not supported yet".to_string());
        }

        let mut modifiers = KeyModifiers::empty();
        let mut key_token: Option<String> = None;

        // 末尾の "++" や単独 "+" をリテラルの '+' キーとして扱えるようにトークン化する。
        let normalized = if first == "+" {
            vec!["+"]
        } else if let Some(prefix) = first.strip_suffix("++") {
            let mut parts: Vec<&str> = prefix.split('+').collect();
            parts.push("+");
            parts
        } else {
            first.split('+').collect()
        };

        for raw in normalized {
            let token = raw.trim();
            if token.is_empty() {
                return Err("invalid empty token in keybind specification".to_string());
            }
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers |= KeyModifiers::CONTROL,
                "alt" | "meta" | "opt" | "option" => modifiers |= KeyModifiers::ALT,
                "shift" => modifiers |= KeyModifiers::SHIFT,
                _ => {
                    if key_token.is_some() {
                        return Err("multiple key tokens in keybind specification".to_string());
                    }
                    // Preserve original case for single ASCII letters so uppercase implies SHIFT.
                    if token.len() == 1 && token.as_bytes()[0].is_ascii_uppercase() {
                        modifiers |= KeyModifiers::SHIFT;
                    }
                    key_token = Some(token.to_ascii_lowercase());
                }
            }
        }

        let key =
            key_token.ok_or_else(|| "missing key token in keybind specification".to_string())?;
        let code = match key.as_str() {
            "enter" | "return" => KeyCode::Enter,
            "esc" | "escape" => KeyCode::Esc,
            "tab" => {
                if modifiers.contains(KeyModifiers::SHIFT) {
                    modifiers.remove(KeyModifiers::SHIFT);
                    KeyCode::BackTab
                } else {
                    KeyCode::Tab
                }
            }
            "backtab" => KeyCode::BackTab,
            "backspace" | "bs" => KeyCode::Backspace,
            "space" => KeyCode::Char(' '),
            "del" | "delete" => KeyCode::Delete,
            "ins" | "insert" => KeyCode::Insert,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pgup" | "pageup" => KeyCode::PageUp,
            "pgdn" | "pagedown" => KeyCode::PageDown,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            other => {
                if let Some(rest) = other.strip_prefix('f') {
                    if let Ok(n) = rest.parse::<u8>() {
                        if (1..=24).contains(&n) {
                            KeyCode::F(n)
                        } else {
                            return Err("function key out of range".to_string());
                        }
                    } else if other.chars().count() == 1 {
                        let c = if modifiers.contains(KeyModifiers::SHIFT) {
                            'F'
                        } else {
                            'f'
                        };
                        KeyCode::Char(c)
                    } else {
                        return Err("unknown key token".to_string());
                    }
                } else if other.chars().count() == 1 {
                    let mut c = other.chars().next().expect("checked single char");
                    // crossterm reports Shift+letter as uppercase Char('A') + SHIFT.
                    if modifiers.contains(KeyModifiers::SHIFT) && c.is_ascii_alphabetic() {
                        c = c.to_ascii_uppercase();
                    }
                    KeyCode::Char(c)
                } else {
                    return Err("unknown key token".to_string());
                }
            }
        };

        Ok(Some(Self::new(code, modifiers)))
    }
}

impl std::fmt::Display for Keybind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts = Vec::new();

        if self.modifiers.contains(KeyModifiers::CONTROL) {
            parts.push("ctrl");
        }
        if self.modifiers.contains(KeyModifiers::ALT) {
            parts.push("alt");
        }
        if self.modifiers.contains(KeyModifiers::SHIFT) {
            parts.push("shift");
        }

        let key_str = match self.code {
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Enter => "enter".to_string(),
            KeyCode::Backspace => "backspace".to_string(),
            KeyCode::Esc => "esc".to_string(),
            KeyCode::Tab => "tab".to_string(),
            KeyCode::BackTab => "shift+tab".to_string(),
            KeyCode::Delete => "del".to_string(),
            KeyCode::Home => "home".to_string(),
            KeyCode::End => "end".to_string(),
            KeyCode::PageUp => "pgup".to_string(),
            KeyCode::PageDown => "pgdn".to_string(),
            KeyCode::Up => "up".to_string(),
            KeyCode::Down => "down".to_string(),
            KeyCode::Left => "left".to_string(),
            KeyCode::Right => "right".to_string(),
            KeyCode::F(n) => format!("f{}", n),
            _ => "?".to_string(),
        };
        parts.push(&key_str);

        write!(f, "{}", parts.join("+"))
    }
}

pub struct KeybindRegistry {
    bindings: HashMap<String, Keybind>,
}

impl Default for KeybindRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl KeybindRegistry {
    pub fn new() -> Self {
        let mut registry = Self {
            bindings: HashMap::new(),
        };
        registry.register_defaults();
        registry
    }

    fn register_defaults(&mut self) {
        self.register("app_exit", Keybind::ctrl(KeyCode::Char('c')));
        self.register("app_exit_alt", Keybind::key(KeyCode::Esc));

        self.register("input_submit", Keybind::key(KeyCode::Enter));
        self.register("input_newline", Keybind::alt(KeyCode::Enter));
        self.register("input_clear", Keybind::ctrl(KeyCode::Char('u')));
        self.register("input_paste", Keybind::ctrl(KeyCode::Char('v')));
        self.register("input_copy", Keybind::ctrl_shift(KeyCode::Char('c')));
        self.register("input_cut", Keybind::ctrl_shift(KeyCode::Char('x')));

        self.register("history_previous", Keybind::alt(KeyCode::Up));
        self.register("history_next", Keybind::alt(KeyCode::Down));

        self.register("command_list", Keybind::ctrl(KeyCode::Char('x')));
        self.register("command_palette", Keybind::ctrl(KeyCode::Char('p')));

        self.register("agent_cycle", Keybind::key(KeyCode::Tab));
        self.register("agent_cycle_reverse", Keybind::key(KeyCode::BackTab));
        self.register("model_cycle", Keybind::ctrl(KeyCode::Char('m')));
        // M-51: ctrl+v は input_paste（標準の貼り付け）と重複するため、
        // variant_cycle 側を alt+v へ変更する（app.rs の参照名はそのまま）。
        self.register("variant_cycle", Keybind::alt(KeyCode::Char('v')));

        self.register("session_parent", Keybind::ctrl(KeyCode::Char('o')));
        self.register("session_child_cycle", Keybind::ctrl(KeyCode::Char('j')));
        self.register(
            "session_child_cycle_reverse",
            Keybind::ctrl(KeyCode::Char('k')),
        );
        self.register("session_rename", Keybind::ctrl(KeyCode::Char('r')));
        self.register("session_delete", Keybind::ctrl(KeyCode::Char('d')));
        self.register("session_interrupt", Keybind::key(KeyCode::Esc));

        self.register("sidebar_toggle", Keybind::ctrl(KeyCode::Char('s')));
        // M-51: app.rs の matches_keybind("display_thinking" / "tool_details") と
        // 同じ名前で登録する。未登録だとトグルが到達不能になる。
        self.register("display_thinking", Keybind::ctrl(KeyCode::Char('t')));
        // ctrl+shift+t は多くのターミナルで ctrl+t と区別できないため alt+t を使う。
        self.register("tool_details", Keybind::alt(KeyCode::Char('t')));
        self.register("help_toggle", Keybind::ctrl(KeyCode::Char('h')));

        self.register("editor_open", Keybind::ctrl(KeyCode::Char('e')));

        self.register("cursor_up", Keybind::key(KeyCode::Up));
        self.register("cursor_down", Keybind::key(KeyCode::Down));
        self.register("cursor_left", Keybind::key(KeyCode::Left));
        self.register("cursor_right", Keybind::key(KeyCode::Right));

        self.register("page_up", Keybind::key(KeyCode::PageUp));
        self.register("page_down", Keybind::key(KeyCode::PageDown));
        self.register("home", Keybind::key(KeyCode::Home));
        self.register("end", Keybind::key(KeyCode::End));
    }

    pub fn register(&mut self, name: &str, keybind: Keybind) {
        self.bindings.insert(name.to_string(), keybind);
    }

    /// `Config.keybinds` の設定値をデフォルトの上へ冪等に適用する。
    ///
    /// - 呼び出しのたびにデフォルトへリセットしてから上書きする。
    /// - 未指定 (`None`) および空白のみの文字列はデフォルトを維持する。
    /// - `"none"` は該当バインドを削除して無効化する。
    /// - 解析できない指定 (未対応の `<leader>` 等) や複数候補指定は生値を出さずに warn する。
    /// - 現時点で TUI の `matches_keybind` で実際に消費されている 17 項目のみを反映する。
    ///   ハードコードまたは未消費の項目 (`app_exit`, `editor_open`, `session_parent`,
    ///   `session_child_cycle`, `session_child_cycle_reverse`, `command_list`, `input_submit`,
    ///   `messages_first`, `messages_last`) は実配線が揃うまで対象外とする。
    pub fn apply_config(&mut self, config: &opencode_config::KeybindsConfig) {
        fn first_non_empty<'a>(candidates: &[Option<&'a str>]) -> Option<&'a str> {
            candidates
                .iter()
                .filter_map(|c| c.map(str::trim).filter(|s| !s.is_empty()))
                .next()
        }

        self.bindings.clear();
        self.register_defaults();

        let mappings: [(&str, Option<&str>); 17] = [
            (
                "sidebar_toggle",
                first_non_empty(&[config.sidebar_toggle.as_deref()]),
            ),
            (
                "session_rename",
                first_non_empty(&[config.session_rename.as_deref()]),
            ),
            (
                "session_delete",
                first_non_empty(&[config.session_delete.as_deref()]),
            ),
            (
                "session_interrupt",
                first_non_empty(&[
                    config.session_interrupt.as_deref(),
                    config.interrupt.as_deref(),
                    config.cancel.as_deref(),
                ]),
            ),
            (
                "agent_cycle",
                first_non_empty(&[config.agent_cycle.as_deref()]),
            ),
            (
                "agent_cycle_reverse",
                first_non_empty(&[config.agent_cycle_reverse.as_deref()]),
            ),
            (
                "model_cycle",
                first_non_empty(&[config.model_cycle_recent.as_deref()]),
            ),
            (
                "variant_cycle",
                first_non_empty(&[config.variant_cycle.as_deref()]),
            ),
            (
                "input_clear",
                first_non_empty(&[config.input_clear.as_deref()]),
            ),
            (
                "input_paste",
                first_non_empty(&[config.input_paste.as_deref()]),
            ),
            (
                "input_newline",
                first_non_empty(&[config.input_newline.as_deref()]),
            ),
            (
                "history_previous",
                first_non_empty(&[config.history_previous.as_deref()]),
            ),
            (
                "history_next",
                first_non_empty(&[config.history_next.as_deref()]),
            ),
            (
                "display_thinking",
                first_non_empty(&[config.display_thinking.as_deref()]),
            ),
            (
                "tool_details",
                first_non_empty(&[config.tool_details.as_deref()]),
            ),
            (
                "page_up",
                first_non_empty(&[config.messages_page_up.as_deref()]),
            ),
            (
                "page_down",
                first_non_empty(&[config.messages_page_down.as_deref()]),
            ),
        ];

        for (name, spec) in mappings {
            let Some(spec) = spec else {
                continue;
            };
            let alt_count = spec
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .count();
            if alt_count > 1 {
                tracing::warn!(
                    keybind = name,
                    "Multiple keybind alternatives configured; only the first entry is active"
                );
            }
            match Keybind::parse_spec(spec) {
                Ok(Some(kb)) => self.register(name, kb),
                Ok(None) => {
                    self.bindings.remove(name);
                }
                Err(err) => {
                    tracing::warn!(
                        keybind = name,
                        reason = %err,
                        "Ignoring unsupported keybind override from config"
                    );
                }
            }
        }
    }

    pub fn get(&self, name: &str) -> Option<&Keybind> {
        self.bindings.get(name)
    }

    pub fn match_key(&self, name: &str, code: KeyCode, modifiers: KeyModifiers) -> bool {
        let Some(kb) = self.bindings.get(name) else {
            return false;
        };

        if kb.code == code && kb.modifiers == modifiers {
            return true;
        }

        // Terminal implementations can report Shift+Tab as either:
        // - KeyCode::BackTab with no modifiers
        // - KeyCode::Tab with SHIFT modifier
        if kb.code == KeyCode::BackTab
            && (kb.modifiers.is_empty() || kb.modifiers == KeyModifiers::SHIFT)
        {
            match (code, modifiers) {
                (KeyCode::BackTab, mods) if mods.is_empty() || mods == KeyModifiers::SHIFT => {
                    return true;
                }
                (KeyCode::Tab, mods) if mods == KeyModifiers::SHIFT => {
                    return true;
                }
                _ => {}
            }
        }

        false
    }

    pub fn print(&self, name: &str) -> String {
        self.bindings
            .get(name)
            .map(|kb| kb.to_string())
            .unwrap_or_else(|| "?".to_string())
    }

    pub fn all(&self) -> &HashMap<String, Keybind> {
        &self.bindings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- LeaderKeyState ---

    #[test]
    fn leader_state_new_and_default_are_inactive() {
        for state in [LeaderKeyState::new(), LeaderKeyState::default()] {
            assert!(!state.active);
            assert!(state.start_time.is_none());
            assert!(state.leader_key.is_none());
        }
    }

    #[test]
    fn leader_state_start_sets_active_time_and_key() {
        let mut state = LeaderKeyState::new();
        state.start(KeyCode::Char('x'));

        assert!(state.active);
        assert!(state.start_time.is_some());
        assert_eq!(state.leader_key, Some(KeyCode::Char('x')));
    }

    #[test]
    fn leader_state_start_refreshes_timer() {
        let mut state = LeaderKeyState::new();
        state.start(KeyCode::Char('a'));
        // Force the recorded start far into the past without waiting.
        state.start_time = Some(Instant::now() - Duration::from_secs(3600));

        state.start(KeyCode::Char('b'));

        assert_eq!(state.leader_key, Some(KeyCode::Char('b')));
        // A fresh start resets the timer, so it must not be expired anymore.
        assert!(!state.check_timeout());
        assert!(state.active);
    }

    #[test]
    fn leader_state_reset_clears_all_fields() {
        let mut state = LeaderKeyState::new();
        state.start(KeyCode::Char('x'));

        state.reset();

        assert!(!state.active);
        assert!(state.start_time.is_none());
        assert!(state.leader_key.is_none());
    }

    #[test]
    fn leader_state_check_timeout_without_start_returns_false() {
        let mut state = LeaderKeyState::new();

        assert!(!state.check_timeout());
        assert!(!state.active);
        assert!(state.start_time.is_none());
    }

    #[test]
    fn leader_state_check_timeout_before_deadline_returns_false() {
        let mut state = LeaderKeyState::new();
        state.start(KeyCode::Char('x'));
        // Set the start time directly so the test never depends on wall-clock waiting.
        state.start_time = Some(Instant::now());

        assert!(!state.check_timeout());
        assert!(state.active);
        assert_eq!(state.leader_key, Some(KeyCode::Char('x')));
        assert!(state.start_time.is_some());
    }

    #[test]
    fn leader_state_check_timeout_after_deadline_returns_true_and_resets() {
        let mut state = LeaderKeyState::new();
        state.start(KeyCode::Char('x'));
        // Move the recorded start safely past the deadline (no sleep involved).
        state.start_time = Some(Instant::now() - Duration::from_millis(LEADER_TIMEOUT_MS + 500));

        assert!(state.check_timeout());
        assert!(!state.active);
        assert!(state.start_time.is_none());
        assert!(state.leader_key.is_none());
    }

    // --- Keybind ---

    #[test]
    fn keybind_constructors_set_code_and_modifiers() {
        let code = KeyCode::Char('a');

        assert_eq!(
            Keybind::new(code, KeyModifiers::ALT).modifiers,
            KeyModifiers::ALT
        );
        assert_eq!(Keybind::key(code).modifiers, KeyModifiers::empty());
        assert_eq!(Keybind::ctrl(code).modifiers, KeyModifiers::CONTROL);
        assert_eq!(Keybind::alt(code).modifiers, KeyModifiers::ALT);
        assert_eq!(Keybind::shift(code).modifiers, KeyModifiers::SHIFT);
        assert_eq!(
            Keybind::ctrl_shift(code).modifiers,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        );

        for bind in [
            Keybind::new(code, KeyModifiers::ALT),
            Keybind::key(code),
            Keybind::ctrl(code),
            Keybind::alt(code),
            Keybind::shift(code),
            Keybind::ctrl_shift(code),
        ] {
            assert_eq!(bind.code, code);
        }
    }

    #[test]
    fn keybind_equality_depends_on_code_and_modifiers() {
        assert_eq!(
            Keybind::ctrl(KeyCode::Char('c')),
            Keybind::ctrl(KeyCode::Char('c'))
        );
        assert_ne!(
            Keybind::ctrl(KeyCode::Char('c')),
            Keybind::alt(KeyCode::Char('c'))
        );
        assert_ne!(
            Keybind::ctrl(KeyCode::Char('c')),
            Keybind::ctrl(KeyCode::Char('d'))
        );
    }

    #[test]
    fn keybind_display_formats_modifiers_and_keys() {
        assert_eq!(Keybind::ctrl(KeyCode::Char('c')).to_string(), "ctrl+c");
        assert_eq!(
            Keybind::ctrl_shift(KeyCode::Char('c')).to_string(),
            "ctrl+shift+c"
        );
        assert_eq!(Keybind::key(KeyCode::Enter).to_string(), "enter");
        assert_eq!(Keybind::alt(KeyCode::Enter).to_string(), "alt+enter");
        assert_eq!(Keybind::key(KeyCode::BackTab).to_string(), "shift+tab");
        assert_eq!(Keybind::key(KeyCode::F(5)).to_string(), "f5");
        assert_eq!(Keybind::key(KeyCode::Char('z')).to_string(), "z");
        // Modifier order is fixed: ctrl, alt, shift.
        let all = Keybind::new(
            KeyCode::Char('a'),
            KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT,
        );
        assert_eq!(all.to_string(), "ctrl+alt+shift+a");
    }

    #[test]
    fn keybind_display_unknown_key_is_question_mark() {
        assert_eq!(Keybind::key(KeyCode::CapsLock).to_string(), "?");
    }

    // --- KeybindRegistry ---

    #[test]
    fn registry_new_contains_default_bindings() {
        let registry = KeybindRegistry::new();

        assert_eq!(
            registry.get("app_exit"),
            Some(&Keybind::ctrl(KeyCode::Char('c')))
        );
        assert_eq!(
            registry.get("input_submit"),
            Some(&Keybind::key(KeyCode::Enter))
        );
        assert!(registry.get("does_not_exist").is_none());
        assert!(!registry.all().is_empty());
        assert!(registry.all().contains_key("app_exit"));
    }

    #[test]
    fn registry_default_and_new_have_same_bindings() {
        let new = KeybindRegistry::new();
        let default = KeybindRegistry::default();

        assert_eq!(new.all(), default.all());
    }

    #[test]
    fn registry_register_overrides_existing_binding() {
        let mut registry = KeybindRegistry::new();
        registry.register("app_exit", Keybind::key(KeyCode::Char('q')));

        assert_eq!(
            registry.get("app_exit"),
            Some(&Keybind::key(KeyCode::Char('q')))
        );
        assert!(registry.match_key("app_exit", KeyCode::Char('q'), KeyModifiers::empty()));
        assert!(!registry.match_key("app_exit", KeyCode::Char('c'), KeyModifiers::CONTROL));
    }

    #[test]
    fn registry_match_key_compares_code_and_modifiers_exactly() {
        let registry = KeybindRegistry::new();

        assert!(registry.match_key("app_exit", KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(!registry.match_key("app_exit", KeyCode::Char('c'), KeyModifiers::empty()));
        assert!(!registry.match_key("app_exit", KeyCode::Char('x'), KeyModifiers::CONTROL));
        assert!(!registry.match_key("unknown", KeyCode::Char('c'), KeyModifiers::CONTROL));
    }

    #[test]
    fn registry_match_key_accepts_backtab_reporting_variants() {
        let registry = KeybindRegistry::new();
        let name = "agent_cycle_reverse";

        assert!(registry.match_key(name, KeyCode::BackTab, KeyModifiers::empty()));
        assert!(registry.match_key(name, KeyCode::BackTab, KeyModifiers::SHIFT));
        assert!(registry.match_key(name, KeyCode::Tab, KeyModifiers::SHIFT));
        // A plain Tab is a different binding (agent_cycle), not the reverse one.
        assert!(!registry.match_key(name, KeyCode::Tab, KeyModifiers::empty()));
        assert!(!registry.match_key(name, KeyCode::BackTab, KeyModifiers::CONTROL));
    }

    #[test]
    fn registry_print_formats_known_and_unknown_bindings() {
        let registry = KeybindRegistry::new();

        assert_eq!(registry.print("app_exit"), "ctrl+c");
        assert_eq!(registry.print("input_newline"), "alt+enter");
        assert_eq!(registry.print("agent_cycle_reverse"), "shift+tab");
        assert_eq!(registry.print("missing"), "?");
    }

    #[test]
    fn registry_registers_view_toggle_keybinds_used_by_app() {
        let registry = KeybindRegistry::new();

        // app.rs の matches_keybind と同じ参照名で登録されていること（M-51）。
        assert_eq!(
            registry.get("display_thinking"),
            Some(&Keybind::ctrl(KeyCode::Char('t')))
        );
        assert_eq!(
            registry.get("tool_details"),
            Some(&Keybind::alt(KeyCode::Char('t')))
        );
        assert!(registry.match_key(
            "display_thinking",
            KeyCode::Char('t'),
            KeyModifiers::CONTROL
        ));
        assert!(registry.match_key("tool_details", KeyCode::Char('t'), KeyModifiers::ALT));
    }

    #[test]
    fn registry_paste_and_variant_cycle_do_not_share_ctrl_v() {
        let registry = KeybindRegistry::new();

        // M-51: ctrl+v は貼り付け専用。variant_cycle は alt+v に退避した。
        assert_eq!(
            registry.get("input_paste"),
            Some(&Keybind::ctrl(KeyCode::Char('v')))
        );
        assert_eq!(
            registry.get("variant_cycle"),
            Some(&Keybind::alt(KeyCode::Char('v')))
        );
        assert!(registry.match_key("input_paste", KeyCode::Char('v'), KeyModifiers::CONTROL));
        assert!(!registry.match_key("variant_cycle", KeyCode::Char('v'), KeyModifiers::CONTROL));
        assert!(registry.match_key("variant_cycle", KeyCode::Char('v'), KeyModifiers::ALT));
    }

    #[test]
    fn keybind_parse_spec_handles_common_formats() {
        assert_eq!(
            Keybind::parse_spec("ctrl+s"),
            Ok(Some(Keybind::ctrl(KeyCode::Char('s'))))
        );
        assert_eq!(
            Keybind::parse_spec("  ALT + Enter "),
            Ok(Some(Keybind::alt(KeyCode::Enter)))
        );
        assert_eq!(
            Keybind::parse_spec("ctrl+shift+c"),
            Ok(Some(Keybind::ctrl_shift(KeyCode::Char('C'))))
        );
        assert_eq!(
            Keybind::parse_spec("shift+a"),
            Ok(Some(Keybind::shift(KeyCode::Char('A'))))
        );
        assert_eq!(
            Keybind::parse_spec("A"),
            Ok(Some(Keybind::shift(KeyCode::Char('A'))))
        );
        assert_eq!(
            Keybind::parse_spec("ctrl+shift+tab"),
            Ok(Some(Keybind::ctrl(KeyCode::BackTab)))
        );
        assert_eq!(
            Keybind::parse_spec("shift+tab"),
            Ok(Some(Keybind::key(KeyCode::BackTab)))
        );
        assert_eq!(
            Keybind::parse_spec("f12"),
            Ok(Some(Keybind::key(KeyCode::F(12))))
        );
        assert_eq!(
            Keybind::parse_spec("pgup,pageup"),
            Ok(Some(Keybind::key(KeyCode::PageUp)))
        );
        assert_eq!(Keybind::parse_spec("none"), Ok(None));
        assert!(Keybind::parse_spec("<leader>s").is_err());
        assert!(Keybind::parse_spec("ctrl+").is_err());
        assert!(Keybind::parse_spec("").is_err());
    }

    #[test]
    fn registry_apply_config_overrides_unbinds_and_ignores_invalid() {
        let mut registry = KeybindRegistry::new();
        let cfg = opencode_config::KeybindsConfig {
            sidebar_toggle: Some("alt+b".to_string()),
            messages_page_up: Some("ctrl+u".to_string()),
            display_thinking: Some("none".to_string()),
            tool_details: Some("<leader>t".to_string()),
            interrupt: Some("ctrl+g".to_string()),
            ..Default::default()
        };

        registry.apply_config(&cfg);

        assert!(registry.match_key("sidebar_toggle", KeyCode::Char('b'), KeyModifiers::ALT));
        assert!(!registry.match_key("sidebar_toggle", KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert!(registry.match_key("page_up", KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert!(registry.get("display_thinking").is_none());
        // 未対応指定はデフォルト維持
        assert!(registry.match_key("tool_details", KeyCode::Char('t'), KeyModifiers::ALT));
        // レガシー interrupt フィールドの反映
        assert!(registry.match_key(
            "session_interrupt",
            KeyCode::Char('g'),
            KeyModifiers::CONTROL
        ));
        // 未指定はデフォルト維持
        assert!(registry.match_key("app_exit", KeyCode::Char('c'), KeyModifiers::CONTROL));
    }

    #[test]
    fn keybind_parse_spec_errors_do_not_leak_raw_values() {
        let secret = "SUPER_SECRET_TOKEN_VALUE";
        for bad in [
            secret.to_string(),
            format!("ctrl+{secret}"),
            format!("{secret}+a"),
            format!("{secret}+"),
        ] {
            let err = Keybind::parse_spec(&bad).expect_err("expected parse error");
            assert!(
                !err.contains(secret),
                "parse_spec error leaked raw input: {}",
                err
            );
        }
    }

    #[test]
    fn registry_apply_config_is_idempotent_and_handles_legacy_fallbacks() {
        let mut registry = KeybindRegistry::new();
        let first = opencode_config::KeybindsConfig {
            display_thinking: Some("none".to_string()),
            session_interrupt: Some("   ".to_string()),
            cancel: Some("ctrl+g".to_string()),
            sidebar_toggle: Some("shift+b".to_string()),
            ..Default::default()
        };
        registry.apply_config(&first);
        assert!(registry.get("display_thinking").is_none());
        assert!(registry.match_key(
            "session_interrupt",
            KeyCode::Char('g'),
            KeyModifiers::CONTROL
        ));
        assert!(registry.match_key("sidebar_toggle", KeyCode::Char('B'), KeyModifiers::SHIFT));

        // 空設定の再適用でデフォルトに戻る（冪等）
        registry.apply_config(&opencode_config::KeybindsConfig::default());
        assert!(registry.match_key(
            "display_thinking",
            KeyCode::Char('t'),
            KeyModifiers::CONTROL
        ));
        assert!(registry.match_key("session_interrupt", KeyCode::Esc, KeyModifiers::empty()));
        assert!(registry.match_key("sidebar_toggle", KeyCode::Char('s'), KeyModifiers::CONTROL));
    }

    #[test]
    fn registry_ctrl_shift_tab_does_not_match_plain_shift_tab() {
        let mut registry = KeybindRegistry::new();
        registry.register("agent_cycle_reverse", Keybind::ctrl(KeyCode::BackTab));
        assert!(registry.match_key(
            "agent_cycle_reverse",
            KeyCode::BackTab,
            KeyModifiers::CONTROL
        ));
        assert!(!registry.match_key(
            "agent_cycle_reverse",
            KeyCode::BackTab,
            KeyModifiers::empty()
        ));
        assert!(!registry.match_key("agent_cycle_reverse", KeyCode::Tab, KeyModifiers::SHIFT));
    }
}
