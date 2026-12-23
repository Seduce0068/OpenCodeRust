//! Slash Commands System
//!
//! Provides a command system for loading and executing slash commands from:
//! - `.opencode/commands/*.md` files
//! - MCP prompts
//! - Built-in commands

use opencode_plugin::{HookContext, HookEvent};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Maximum size of a custom command `.md` file loaded from `.opencode/commands/` (1 MiB).
const MAX_COMMAND_FILE_BYTES: usize = 1024 * 1024;

/// Domain error produced by the command system.
///
/// The public methods return `Result<_, CommandError>`, exposing the domain
/// error directly at the API boundary. Lower-level failures are recorded in
/// `source` fields and exposed through [`std::error::Error::source`], so the
/// cause chain is preserved. Callers that return `anyhow::Result` can still
/// use `?` via anyhow's blanket `From<E>` impl.
#[derive(Debug)]
pub enum CommandError {
    /// No command with the requested name is registered.
    NotFound {
        /// Name that was looked up.
        name: String,
    },
    /// The glob pattern used to discover command files is malformed.
    InvalidPattern {
        /// Pattern that could not be parsed.
        pattern: String,
        /// Underlying glob parsing failure.
        source: glob::PatternError,
    },
    /// A path returned by the glob iterator could not be resolved.
    DirectoryEntry {
        /// Underlying glob iteration failure.
        source: glob::GlobError,
    },
    /// A command markdown file could not be read.
    ReadFile {
        /// Path of the file that could not be read.
        path: PathBuf,
        /// Underlying I/O failure.
        source: std::io::Error,
    },
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound { name } => write!(f, "Command not found: {name}"),
            Self::InvalidPattern { pattern, .. } => {
                write!(f, "Invalid command glob pattern: {pattern}")
            }
            Self::DirectoryEntry { .. } => write!(f, "Failed to read command directory entry"),
            Self::ReadFile { path, .. } => {
                write!(f, "Failed to read command file: {}", path.display())
            }
        }
    }
}

impl std::error::Error for CommandError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotFound { .. } => None,
            Self::InvalidPattern { source, .. } => Some(source),
            Self::DirectoryEntry { source } => Some(source),
            Self::ReadFile { source, .. } => Some(source),
        }
    }
}

/// Command metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Command {
    pub name: String,
    pub description: String,
    pub template: String,
    pub source: CommandSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum CommandSource {
    File(PathBuf),
    Builtin,
    Mcp { server: String, prompt: String },
    Skill { name: String },
}

/// Command execution context
#[derive(Debug, Clone)]
pub struct CommandContext {
    pub arguments: Vec<String>,
    pub variables: HashMap<String, String>,
    pub working_directory: PathBuf,
}

impl CommandContext {
    pub fn new(working_directory: PathBuf) -> Self {
        Self {
            arguments: Vec::new(),
            variables: HashMap::new(),
            working_directory,
        }
    }

    pub fn with_arguments(mut self, args: Vec<String>) -> Self {
        self.arguments = args;
        self
    }

    pub fn with_variable(mut self, key: String, value: String) -> Self {
        self.variables.insert(key, value);
        self
    }
}

/// Command registry for loading and executing commands
pub struct CommandRegistry {
    commands: HashMap<String, Command>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        let mut registry = Self {
            commands: HashMap::new(),
        };
        registry.register_builtin_commands();
        registry
    }

    /// Register built-in commands
    fn register_builtin_commands(&mut self) {
        self.register(Command {
            name: "init".to_string(),
            description: "Initialize OpenCode in the current project".to_string(),
            template: include_str!("../commands/init.md").to_string(),
            source: CommandSource::Builtin,
        });

        self.register(Command {
            name: "review".to_string(),
            description: "Review the current changes in the project".to_string(),
            template: include_str!("../commands/review.md").to_string(),
            source: CommandSource::Builtin,
        });

        self.register(Command {
            name: "commit".to_string(),
            description: "Create a git commit with the current changes".to_string(),
            template: include_str!("../commands/commit.md").to_string(),
            source: CommandSource::Builtin,
        });

        self.register(Command {
            name: "test".to_string(),
            description: "Run tests for the project".to_string(),
            template: include_str!("../commands/test.md").to_string(),
            source: CommandSource::Builtin,
        });
    }

    /// Register a new command
    pub fn register(&mut self, command: Command) {
        self.commands.insert(command.name.clone(), command);
    }

    /// Get a command by name
    pub fn get(&self, name: &str) -> Option<&Command> {
        self.commands.get(name)
    }

    /// List all available commands
    pub fn list(&self) -> Vec<&Command> {
        self.commands.values().collect()
    }

    /// Load commands from .opencode/commands directory
    pub fn load_from_directory(&mut self, project_dir: &Path) -> Result<(), CommandError> {
        let commands_dir = project_dir.join(".opencode/commands");

        if !commands_dir.exists() {
            return Ok(());
        }

        let entries =
            std::fs::read_dir(&commands_dir).map_err(|source| CommandError::ReadFile {
                path: commands_dir.clone(),
                source,
            })?;

        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| CommandError::ReadFile {
                path: commands_dir.clone(),
                source,
            })?;
            let file_type = entry.file_type().map_err(|source| CommandError::ReadFile {
                path: entry.path(),
                source,
            })?;
            if !file_type.is_file() {
                continue;
            }
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
                continue;
            }
            paths.push(path);
        }
        paths.sort();

        for path in paths {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();

            let template = read_command_file_bounded(&path, MAX_COMMAND_FILE_BYTES)?;
            let description = extract_description(&template)
                .unwrap_or_else(|| format!("Custom command: {}", name));

            self.register(Command {
                name: name.clone(),
                description,
                template,
                source: CommandSource::File(path),
            });
        }

        Ok(())
    }

    pub fn parse(&self, input: &str) -> Option<(&Command, Vec<String>)> {
        let input = input.trim_start();

        if !input.starts_with('/') {
            return None;
        }

        let input = &input[1..];
        let parts: Vec<&str> = input.split_whitespace().collect();

        if parts.is_empty() {
            return None;
        }

        let name = parts[0];
        let args: Vec<String> = parts[1..].iter().map(|s| s.to_string()).collect();

        self.commands.get(name).map(|cmd| (cmd, args))
    }

    /// Execute a command and return the rendered template
    pub fn execute(&self, name: &str, ctx: CommandContext) -> Result<String, CommandError> {
        let command = self
            .commands
            .get(name)
            .ok_or_else(|| CommandError::NotFound {
                name: name.to_string(),
            })?;

        Ok(self.render_template(&command.template, ctx))
    }

    /// Execute a command with plugin hooks (async version)
    pub async fn execute_with_hooks(
        &self,
        name: &str,
        ctx: CommandContext,
    ) -> Result<String, CommandError> {
        let command = self
            .commands
            .get(name)
            .ok_or_else(|| CommandError::NotFound {
                name: name.to_string(),
            })?;

        let mut rendered = self.render_template(&command.template, ctx.clone());

        // Plugin hook: command.execute.before
        let hook_outputs = opencode_plugin::trigger_collect(
            HookContext::new(HookEvent::CommandExecuteBefore)
                .with_data("command", serde_json::json!(name))
                .with_data("source", serde_json::json!(format!("{:?}", command.source)))
                .with_data("arguments", serde_json::json!(ctx.arguments.join(" ")))
                .with_data(
                    "parts",
                    serde_json::json!([{
                        "type": "text",
                        "text": rendered
                    }]),
                ),
        )
        .await;
        for output in hook_outputs {
            let Some(payload) = output.payload.as_ref() else {
                continue;
            };
            apply_command_hook_payload(&mut rendered, payload);
        }

        Ok(rendered)
    }

    fn render_template(&self, template: &str, ctx: CommandContext) -> String {
        let mut result = String::with_capacity(template.len());
        let mut rest = template;

        while let Some(index) = rest.find('$') {
            result.push_str(&rest[..index]);
            let tail = &rest[index..];
            match Self::resolve_placeholder(tail, &ctx) {
                Some((value, consumed)) => {
                    result.push_str(&value);
                    rest = &tail[consumed..];
                }
                None => {
                    result.push('$');
                    rest = &tail[1..];
                }
            }
        }
        result.push_str(rest);
        result
    }

    /// Resolve one `$...` placeholder at the start of `input`.
    ///
    /// Returns the replacement and the number of bytes consumed. The template
    /// is scanned once, so a placeholder inside a replacement is never expanded
    /// a second time.
    fn resolve_placeholder(input: &str, ctx: &CommandContext) -> Option<(String, usize)> {
        if let Some(braced) = input.strip_prefix("${") {
            let end = braced.find('}')?;
            let key = &braced[..end];
            return ctx
                .variables
                .get(key)
                .map(|value| (value.clone(), 2 + end + 1));
        }

        if let Some(rest) = input.strip_prefix("$ARGUMENTS") {
            if !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                return Some((ctx.arguments.join(" "), "$ARGUMENTS".len()));
            }
        }

        if let Some(rest) = input.strip_prefix("$ENV_") {
            let name_len = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .map(char::len_utf8)
                .sum::<usize>();
            if name_len > 0 {
                let name = &rest[..name_len];
                return std::env::var(name).ok().map(|value| (value, 5 + name_len));
            }
        }

        let digits = input[1..]
            .chars()
            .take_while(char::is_ascii_digit)
            .map(char::len_utf8)
            .sum::<usize>();
        if digits > 0 {
            let index: usize = input[1..1 + digits].parse().ok()?;
            if index > 0 {
                return ctx
                    .arguments
                    .get(index - 1)
                    .map(|value| (value.clone(), 1 + digits));
            }
        }

        None
    }
}

fn command_payload_object(
    payload: &serde_json::Value,
) -> Option<&serde_json::Map<String, serde_json::Value>> {
    payload
        .get("output")
        .and_then(|value| value.as_object())
        .or_else(|| payload.as_object())
        .or_else(|| payload.get("data").and_then(|value| value.as_object()))
}

fn apply_command_hook_payload(rendered: &mut String, payload: &serde_json::Value) {
    let Some(object) = command_payload_object(payload) else {
        return;
    };

    if let Some(text) = object
        .get("output")
        .and_then(|value| value.as_str())
        .or_else(|| object.get("template").and_then(|value| value.as_str()))
    {
        *rendered = text.to_string();
        return;
    }

    let Some(parts) = object.get("parts").and_then(|value| value.as_array()) else {
        return;
    };

    let text = parts
        .iter()
        .filter_map(|part| part.as_object())
        .filter(|part| {
            part.get("type")
                .and_then(|value| value.as_str())
                .map(|kind| kind == "text")
                .unwrap_or(false)
        })
        .filter_map(|part| part.get("text").and_then(|value| value.as_str()))
        .collect::<Vec<_>>()
        .join("\n");

    if !text.is_empty() {
        *rendered = text;
    }
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn read_command_file_bounded(path: &Path, max_bytes: usize) -> Result<String, CommandError> {
    let file = std::fs::File::open(path).map_err(|source| CommandError::ReadFile {
        path: path.to_path_buf(),
        source,
    })?;
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1) as u64)
        .read_to_end(&mut buf)
        .map_err(|source| CommandError::ReadFile {
            path: path.to_path_buf(),
            source,
        })?;
    if buf.len() > max_bytes {
        return Err(CommandError::ReadFile {
            path: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "command file exceeds maximum readable size of {} bytes",
                    max_bytes
                ),
            ),
        });
    }
    String::from_utf8(buf).map_err(|err| CommandError::ReadFile {
        path: path.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, err),
    })
}

/// Extract description from markdown (first line after # if present)
fn extract_description(content: &str) -> Option<String> {
    let lines: Vec<&str> = content.lines().collect();

    for line in lines {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            return Some(trimmed.trim_start_matches('#').trim().to_string());
        }
        if !trimmed.is_empty() && !trimmed.starts_with("<!--") {
            return Some(format!(
                "Command: {}",
                trimmed.chars().take(50).collect::<String>()
            ));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_command() {
        let registry = CommandRegistry::new();

        let result = registry.parse("/init my-project");
        assert!(result.is_some());

        let (cmd, args) = result.unwrap();
        assert_eq!(cmd.name, "init");
        assert_eq!(args, vec!["my-project"]);
    }

    #[test]
    fn test_render_template() {
        let registry = CommandRegistry::new();
        let ctx = CommandContext::new(PathBuf::from("/tmp"))
            .with_arguments(vec!["arg1".to_string(), "arg2".to_string()])
            .with_variable("PROJECT".to_string(), "test-project".to_string());

        let result = registry.render_template("Hello $1 and $2. Project: ${PROJECT}", ctx);
        assert_eq!(result, "Hello arg1 and arg2. Project: test-project");
    }

    #[test]
    fn test_render_template_does_not_confuse_double_digit_arguments() {
        let registry = CommandRegistry::new();
        let args: Vec<String> = (1..=10).map(|n| format!("arg{n}")).collect();
        let ctx = CommandContext::new(PathBuf::from("/tmp")).with_arguments(args);

        let result = registry.render_template("$10 then $1", ctx);
        assert_eq!(result, "arg10 then arg1");
    }

    #[test]
    fn test_render_template_does_not_reprocess_inserted_text() {
        let registry = CommandRegistry::new();
        let ctx = CommandContext::new(PathBuf::from("/tmp"))
            .with_arguments(vec!["$2".to_string(), "B".to_string()]);
        assert_eq!(registry.render_template("$1 and $2", ctx), "$2 and B");

        let ctx = CommandContext::new(PathBuf::from("/tmp")).with_arguments(vec!["$1".to_string()]);
        assert_eq!(registry.render_template("$ARGUMENTS", ctx), "$1");
    }

    #[test]
    fn test_render_template_leaves_unknown_index_untouched() {
        let registry = CommandRegistry::new();
        let ctx =
            CommandContext::new(PathBuf::from("/tmp")).with_arguments(vec!["only".to_string()]);
        assert_eq!(registry.render_template("$10 and $1", ctx), "$10 and only");
    }

    #[test]
    fn test_execute_unknown_command_returns_domain_error() {
        let registry = CommandRegistry::new();
        let error = registry
            .execute("missing", CommandContext::new(PathBuf::from("/tmp")))
            .expect_err("unknown command must fail");

        assert!(matches!(
            error,
            CommandError::NotFound { ref name } if name == "missing"
        ));
        assert_eq!(error.to_string(), "Command not found: missing");
    }

    #[test]
    fn test_command_error_keeps_source_through_anyhow_conversion() {
        let error = CommandError::ReadFile {
            path: PathBuf::from("/tmp/missing.md"),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "boom"),
        };
        let anyhow_error = anyhow::Error::from(error);

        let io_error = anyhow_error
            .source()
            .and_then(|source| source.downcast_ref::<std::io::Error>())
            .expect("io error must remain reachable through source()");
        assert_eq!(io_error.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn test_load_from_directory_handles_glob_metacharacters_in_path() {
        let base =
            std::env::temp_dir().join(format!("opencode-cmd-[bracket]-{}", std::process::id()));
        let cmd_dir = base.join(".opencode/commands");
        std::fs::create_dir_all(&cmd_dir).unwrap();
        std::fs::write(
            cmd_dir.join("hello.md"),
            "# Say hello
Hi $1",
        )
        .unwrap();

        let mut registry = CommandRegistry::new();
        registry.load_from_directory(&base).unwrap();
        let cmd = registry.get("hello").expect("command should be loaded");
        assert_eq!(cmd.description, "Say hello");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_load_from_directory_rejects_oversized_command_file() {
        let base =
            std::env::temp_dir().join(format!("opencode-cmd-oversized-{}", std::process::id()));
        let cmd_dir = base.join(".opencode/commands");
        std::fs::create_dir_all(&cmd_dir).unwrap();
        std::fs::write(
            cmd_dir.join("huge.md"),
            "a".repeat(MAX_COMMAND_FILE_BYTES + 1),
        )
        .unwrap();

        let mut registry = CommandRegistry::new();
        let err = registry
            .load_from_directory(&base)
            .expect_err("oversized command file must fail");
        assert!(matches!(err, CommandError::ReadFile { .. }));

        let _ = std::fs::remove_dir_all(&base);
    }
}
