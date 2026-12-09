pub mod built_in;
pub mod llm;
// pub mod echo;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::RwLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginTier {
    BuiltIn,
    User,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginOutputChunk {
    pub run_id: String,
    pub stream: String, // "stdout" | "stderr"
    pub line: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginOutputDone {
    pub run_id: String,
    pub code: Option<i32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginCallContext {
    pub run_id: String,
    pub raw_input: String,
    pub mode: String,
    pub cwd: Option<String>,
}

/// Internal representation of how a plugin command can be called.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InvocationSpec {
    pub usage: String,
    pub aliases: Vec<String>,
    pub allowed_flags: Vec<String>,
    pub examples: Vec<String>,
}

/// Short one-line summary + multi-line detailed help.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HelpSpec {
    pub short: String,
    pub detailed: String,
}

#[derive(Clone)]
pub struct ScopedConfigStore {
    plugin_id: String,
    config_path: PathBuf,
    default_config: Value,
}

impl ScopedConfigStore {
    pub fn new(config_root: &Path, plugin_id: &str, default_config: Value) -> Self {
        let safe_name: String = plugin_id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        Self {
            plugin_id: plugin_id.to_string(),
            config_path: config_root
                .join("plugin_configs")
                .join(format!("{safe_name}.json")),
            default_config,
        }
    }

    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    pub fn read_config(&self) -> Result<Value, String> {
        if !self.config_path.exists() {
            return Ok(self.default_config.clone());
        }
        let raw = fs::read_to_string(&self.config_path)
            .map_err(|e| format!("Failed reading config for '{}': {e}", self.plugin_id))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("Invalid JSON config for '{}': {e}", self.plugin_id))
    }

    pub fn write_config(&self, value: Value) -> Result<(), String> {
        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating plugin config dir: {e}"))?;
        }
        let serialized = serde_json::to_string_pretty(&value)
            .map_err(|e| format!("Failed serializing config for '{}': {e}", self.plugin_id))?;
        fs::write(&self.config_path, serialized)
            .map_err(|e| format!("Failed writing config for '{}': {e}", self.plugin_id))
    }
}

pub struct PluginContext<'a> {
    pub app: &'a AppHandle,
    pub config: ScopedConfigStore,
}

impl<'a> PluginContext<'a> {
    pub fn emit_line(&self, run_id: &str, stream: &str, line: impl Into<String>) {
        let _ = self.app.emit(
            "shell://chunk",
            PluginOutputChunk {
                run_id: run_id.to_string(),
                stream: stream.to_string(),
                line: line.into(),
            },
        );
    }

    pub fn emit_done(&self, run_id: &str, code: Option<i32>) {
        let _ = self.app.emit(
            "shell://done",
            PluginOutputDone {
                run_id: run_id.to_string(),
                code,
            },
        );
    }
}

#[async_trait::async_trait]
pub trait LauncherPlugin: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn tier(&self) -> PluginTier;
    fn priority(&self) -> i32;
    fn commands(&self) -> &[&str];

    /// Internal property controlling whether this plugin is enabled by default.
    fn enabled(&self) -> bool {
        true
    }

    fn protected(&self) -> bool {
        self.id() == "xct_internal"
    }

    fn default_config(&self) -> Value {
        serde_json::json!({})
    }

    /// Internal representation of how this plugin can be called.
    fn invocation(&self) -> InvocationSpec {
        let primary = self.commands().first().copied().unwrap_or(self.id());
        InvocationSpec {
            usage: format!("{primary} [args...]"),
            aliases: self
                .commands()
                .iter()
                .skip(1)
                .map(|s| (*s).to_string())
                .collect(),
            allowed_flags: Vec::new(),
            examples: vec![primary.to_string()],
        }
    }

    /// Short summary + multi-line help text.
    fn help(&self) -> HelpSpec {
        HelpSpec {
            short: format!("{} plugin", self.name()),
            detailed: format!("{}\nUsage: {}", self.name(), self.invocation().usage),
        }
    }

    async fn on_load(&self, _ctx: &PluginContext<'_>) -> Result<(), String> {
        Ok(())
    }

    async fn on_exit(&self, _ctx: &PluginContext<'_>) -> Result<(), String> {
        Ok(())
    }

    async fn on_call(
        &self,
        args: &[String],
        ctx: &PluginContext<'_>,
        call_ctx: &PluginCallContext,
    ) -> Result<(), String>;
}

/// Link-time auto-registration entry. Any plugin can submit a constructor here
/// without touching a central registry list.
pub struct PluginRegistration {
    pub constructor: fn() -> Arc<dyn LauncherPlugin>,
}

inventory::collect!(PluginRegistration);

#[derive(Debug, Deserialize)]
struct UserPluginManifest {
    id: String,
    name: String,
    #[serde(default = "default_user_priority")]
    priority: i32,
    commands: Vec<String>,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    usage: Option<String>,
    #[serde(default)]
    short_help: Option<String>,
    #[serde(default)]
    detailed_help: Option<String>,
    #[serde(default)]
    default_config: Option<Value>,
}

fn default_user_priority() -> i32 {
    200
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PluginToggleState {
    enabled: HashMap<String, bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub tier: PluginTier,
    pub priority: i32,
    pub commands: Vec<String>,
    pub enabled: bool,
    pub protected: bool,
    pub invocation: InvocationSpec,
    pub help: HelpSpec,
}

struct LoadedEntry {
    plugin: Arc<dyn LauncherPlugin>,
    enabled: bool,
}

pub struct PluginRegistry {
    pub(crate) root_dir: PathBuf,
    toggle_path: PathBuf,
    toggles: PluginToggleState,
    entries: Vec<LoadedEntry>,
    command_map: HashMap<String, usize>,
}

impl Default for PluginRegistry {
    fn default() -> Self {
        Self {
            root_dir: PathBuf::new(),
            toggle_path: PathBuf::new(),
            toggles: PluginToggleState::default(),
            entries: Vec::new(),
            command_map: HashMap::new(),
        }
    }
}

impl PluginRegistry {
    pub fn new(app: &AppHandle) -> Result<Self, String> {
        let root_dir = app
            .path()
            .app_config_dir()
            .map_err(|e| format!("Failed resolving app config dir: {e}"))?;
        fs::create_dir_all(&root_dir)
            .map_err(|e| format!("Failed creating app config dir: {e}"))?;

        let toggle_path = root_dir.join("plugins.json");
        let toggles = if toggle_path.exists() {
            let raw = fs::read_to_string(&toggle_path)
                .map_err(|e| format!("Failed reading plugins.json: {e}"))?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            PluginToggleState::default()
        };

        Ok(Self {
            root_dir,
            toggle_path,
            toggles,
            entries: Vec::new(),
            command_map: HashMap::new(),
        })
    }

    fn save_toggles(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.toggles)
            .map_err(|e| format!("Failed serializing plugins.json: {e}"))?;
        fs::write(&self.toggle_path, json).map_err(|e| format!("Failed writing plugins.json: {e}"))
    }

    pub fn is_enabled(&self, plugin: &dyn LauncherPlugin) -> bool {
        if plugin.protected() {
            return true;
        }
        self.toggles
            .enabled
            .get(plugin.id())
            .copied()
            .unwrap_or_else(|| plugin.enabled())
    }

    pub fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) -> Result<(), String> {
        if plugin_id == "xct_internal" && !enabled {
            return Err("Plugin 'xct_internal' is protected and cannot be disabled.".into());
        }
        self.toggles.enabled.insert(plugin_id.to_string(), enabled);
        self.save_toggles()?;
        for entry in &mut self.entries {
            if entry.plugin.id() == plugin_id && !entry.plugin.protected() {
                entry.enabled = enabled;
            }
        }
        self.rebuild_command_map();
        Ok(())
    }

    pub fn set_all_plugins_enabled(&mut self, enabled: bool) -> Result<(), String> {
        for entry in &mut self.entries {
            if entry.plugin.protected() {
                entry.enabled = true;
                self.toggles
                    .enabled
                    .insert(entry.plugin.id().to_string(), true);
            } else {
                entry.enabled = enabled;
                self.toggles
                    .enabled
                    .insert(entry.plugin.id().to_string(), enabled);
            }
        }
        self.save_toggles()?;
        self.rebuild_command_map();
        Ok(())
    }

    pub fn context_for<'a>(
        &self,
        app: &'a AppHandle,
        plugin: &dyn LauncherPlugin,
    ) -> PluginContext<'a> {
        PluginContext {
            app,
            config: ScopedConfigStore::new(&self.root_dir, plugin.id(), plugin.default_config()),
        }
    }

    /// Dynamically discovers every plugin registered via `inventory::submit!` plus user plugins
    /// in `<app_config_dir>/plugins/<id>/plugin.json`, loads them in priority order, and runs `on_load`.
    pub async fn load_all(&mut self, app: &AppHandle) -> Result<(), String> {
        let mut candidates: Vec<Arc<dyn LauncherPlugin>> = inventory::iter::<PluginRegistration>
            .into_iter()
            .map(|reg| (reg.constructor)())
            .collect();

        candidates.extend(self.discover_user_plugins()?);

        candidates.sort_by(|a, b| {
            let a_rank = if a.protected() {
                i32::MIN
            } else {
                a.priority()
            };
            let b_rank = if b.protected() {
                i32::MIN
            } else {
                b.priority()
            };
            a_rank
                .cmp(&b_rank)
                .then_with(|| match (a.tier(), b.tier()) {
                    (PluginTier::BuiltIn, PluginTier::User) => std::cmp::Ordering::Less,
                    (PluginTier::User, PluginTier::BuiltIn) => std::cmp::Ordering::Greater,
                    _ => a.id().cmp(b.id()),
                })
        });

        let mut seen_ids = HashSet::new();
        let mut loaded = Vec::new();

        for plugin in candidates {
            if !seen_ids.insert(plugin.id().to_string()) {
                continue;
            }
            let enabled = self.is_enabled(plugin.as_ref());
            let entry = LoadedEntry {
                plugin: plugin.clone(),
                enabled,
            };

            if enabled {
                let ctx = self.context_for(app, plugin.as_ref());
                plugin.on_load(&ctx).await?;
            }

            loaded.push(entry);
        }

        self.entries = loaded;
        self.rebuild_command_map();
        Ok(())
    }

    pub async fn exit_all(&self, app: &AppHandle) {
        for entry in &self.entries {
            if entry.enabled {
                let ctx = self.context_for(app, entry.plugin.as_ref());
                let _ = entry.plugin.on_exit(&ctx).await;
            }
        }
    }

    fn rebuild_command_map(&mut self) {
        self.command_map.clear();

        for (idx, entry) in self.entries.iter().enumerate() {
            if !entry.enabled
                || entry.plugin.tier() != PluginTier::BuiltIn
                || entry.plugin.protected()
            {
                continue;
            }
            for cmd in entry.plugin.commands() {
                self.command_map.insert(cmd.to_lowercase(), idx);
            }
        }

        for (idx, entry) in self.entries.iter().enumerate() {
            if !entry.enabled || entry.plugin.tier() != PluginTier::User {
                continue;
            }
            for cmd in entry.plugin.commands() {
                self.command_map.insert(cmd.to_lowercase(), idx);
            }
        }

        for (idx, entry) in self.entries.iter().enumerate() {
            if entry.enabled && entry.plugin.protected() {
                for cmd in entry.plugin.commands() {
                    self.command_map.insert(cmd.to_lowercase(), idx);
                }
            }
        }
    }

    pub fn resolve_command(&self, cmd_name: &str) -> Option<Arc<dyn LauncherPlugin>> {
        let idx = self.command_map.get(&cmd_name.to_lowercase())?;
        let entry = self.entries.get(*idx)?;
        if entry.enabled {
            Some(entry.plugin.clone())
        } else {
            None
        }
    }

    pub fn find_plugin_by_command_or_id(&self, query: &str) -> Option<Arc<dyn LauncherPlugin>> {
        if let Some(p) = self.resolve_command(query) {
            return Some(p);
        }
        self.entries
            .iter()
            .find(|e| e.plugin.id().eq_ignore_ascii_case(query))
            .map(|e| e.plugin.clone())
    }

    pub fn list_plugins(&self) -> Vec<PluginInfo> {
        self.entries
            .iter()
            .map(|e| PluginInfo {
                id: e.plugin.id().to_string(),
                name: e.plugin.name().to_string(),
                tier: e.plugin.tier(),
                priority: e.plugin.priority(),
                commands: e
                    .plugin
                    .commands()
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect(),
                enabled: e.enabled,
                protected: e.plugin.protected(),
                invocation: e.plugin.invocation(),
                help: e.plugin.help(),
            })
            .collect()
    }

    fn discover_user_plugins(&self) -> Result<Vec<Arc<dyn LauncherPlugin>>, String> {
        let user_dir = self.root_dir.join("plugins");
        if !user_dir.exists() {
            let _ = fs::create_dir_all(&user_dir);
            return Ok(Vec::new());
        }

        let mut found = Vec::new();
        let entries =
            fs::read_dir(&user_dir).map_err(|e| format!("Failed reading user plugins dir: {e}"))?;

        for item in entries.flatten() {
            let path = item.path();
            if !path.is_dir() {
                continue;
            }
            let manifest_path = path.join("plugin.json");
            if !manifest_path.exists() {
                continue;
            }
            let raw = fs::read_to_string(&manifest_path)
                .map_err(|e| format!("Failed reading {}: {e}", manifest_path.display()))?;
            let manifest: UserPluginManifest = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid manifest {}: {e}", manifest_path.display()))?;

            if manifest.id == "xct_internal" {
                continue;
            }

            let command_refs: Vec<&'static str> = manifest
                .commands
                .iter()
                .map(|c| Box::leak(c.clone().into_boxed_str()) as &'static str)
                .collect();

            found.push(Arc::new(ManifestUserPlugin {
                manifest,
                command_refs,
            }) as Arc<dyn LauncherPlugin>);
        }

        Ok(found)
    }
}

struct ManifestUserPlugin {
    manifest: UserPluginManifest,
    command_refs: Vec<&'static str>,
}

#[async_trait::async_trait]
impl LauncherPlugin for ManifestUserPlugin {
    fn id(&self) -> &str {
        &self.manifest.id
    }

    fn name(&self) -> &str {
        &self.manifest.name
    }

    fn tier(&self) -> PluginTier {
        PluginTier::User
    }

    fn priority(&self) -> i32 {
        self.manifest.priority
    }

    fn commands(&self) -> &[&str] {
        &self.command_refs
    }

    fn enabled(&self) -> bool {
        self.manifest.enabled
    }

    fn default_config(&self) -> Value {
        self.manifest
            .default_config
            .clone()
            .unwrap_or_else(|| serde_json::json!({}))
    }

    fn invocation(&self) -> InvocationSpec {
        let primary = self
            .manifest
            .commands
            .first()
            .cloned()
            .unwrap_or_else(|| self.manifest.id.clone());
        InvocationSpec {
            usage: self
                .manifest
                .usage
                .clone()
                .unwrap_or_else(|| format!("{primary} [args...]")),
            aliases: self.manifest.commands.iter().skip(1).cloned().collect(),
            allowed_flags: Vec::new(),
            examples: vec![primary],
        }
    }

    fn help(&self) -> HelpSpec {
        let inv = self.invocation();
        HelpSpec {
            short: self
                .manifest
                .short_help
                .clone()
                .unwrap_or_else(|| format!("{} (user plugin)", self.manifest.name)),
            detailed: self.manifest.detailed_help.clone().unwrap_or_else(|| {
                format!(
                    "{}\nUsage: {}\nCommands: {}",
                    self.manifest.name,
                    inv.usage,
                    self.manifest.commands.join(", ")
                )
            }),
        }
    }

    async fn on_call(
        &self,
        args: &[String],
        ctx: &PluginContext<'_>,
        call_ctx: &PluginCallContext,
    ) -> Result<(), String> {
        let cfg = ctx.config.read_config()?;
        let greeting = cfg
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("User plugin invoked");
        ctx.emit_line(
            &call_ctx.run_id,
            "stdout",
            format!(
                "[{}] {greeting} | args: {}",
                self.manifest.id,
                args.join(" ")
            ),
        );
        ctx.emit_done(&call_ctx.run_id, Some(0));
        Ok(())
    }
}

pub type SharedPluginRegistry = Arc<RwLock<PluginRegistry>>;
