use crate::plugins::{
    HelpSpec, InvocationSpec, LauncherPlugin, PluginCallContext, PluginContext, PluginRegistration,
    PluginTier,
};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::Arc;

/// 1. App-related internal plugin (`xct_internal`): protected, always enabled.
pub struct XctInternalPlugin;

inventory::submit! {
    PluginRegistration {
        constructor: || Arc::new(XctInternalPlugin),
    }
}

#[async_trait::async_trait]
impl LauncherPlugin for XctInternalPlugin {
    fn id(&self) -> &str {
        "xct_internal"
    }

    fn name(&self) -> &str {
        "XCT Internal Core"
    }

    fn tier(&self) -> PluginTier {
        PluginTier::BuiltIn
    }

    fn priority(&self) -> i32 {
        0
    }

    fn commands(&self) -> &[&str] {
        &["help", "plugins", "plugin"]
    }

    fn enabled(&self) -> bool {
        true
    }

    fn protected(&self) -> bool {
        true
    }

    fn invocation(&self) -> InvocationSpec {
        InvocationSpec {
            usage: "help [command] | plugins | plugin <enable|disable|reload> [id]".into(),
            aliases: vec!["help".into(), "plugins".into(), "plugin".into()],
            allowed_flags: Vec::new(),
            examples: vec![
                "help".into(),
                "help calc".into(),
                "plugins".into(),
                "plugin disable ls".into(),
            ],
        }
    }

    fn help(&self) -> HelpSpec {
        HelpSpec {
            short: "Built-in help, plugin listing, and enable/disable controls".into(),
            detailed: "\
XCT Internal Core
  help [command]                 Show short help for all commands, or detailed help for one.
  plugins                        Toggle or inspect registered plugins.
  plugin enable <id>             Enable a plugin by ID.
  plugin disable <id>            Disable a non-protected plugin by ID.
  plugin reload                  Reload built-in and user plugins."
                .into(),
        }
    }

    async fn on_call(
        &self,
        args: &[String],
        ctx: &PluginContext<'_>,
        call_ctx: &PluginCallContext,
    ) -> Result<(), String> {
        let sub = args.first().map(|s| s.to_lowercase()).unwrap_or_default();
        match sub.as_str() {
            "" => {
                ctx.emit_line(&call_ctx.run_id, "stdout", self.help().detailed);
                ctx.emit_done(&call_ctx.run_id, Some(0));
            }
            _ => {
                ctx.emit_line(
                    &call_ctx.run_id,
                    "stdout",
                    format!("xct_internal received: {}", args.join(" ")),
                );
                ctx.emit_done(&call_ctx.run_id, Some(0));
            }
        }
        Ok(())
    }
}

/// 2. Echo plugin: minimal example echoing args & call context.
// pub struct EchoPlugin;

// inventory::submit! {
//     PluginRegistration {
//         constructor: || Arc::new(EchoPlugin),
//     }
// }

// #[async_trait::async_trait]
// impl LauncherPlugin for EchoPlugin {
//     fn id(&self) -> &str {
//         "echo"
//     }

//     fn name(&self) -> &str {
//         "Echo"
//     }

//     fn tier(&self) -> PluginTier {
//         PluginTier::BuiltIn
//     }

//     fn priority(&self) -> i32 {
//         15
//     }

//     fn commands(&self) -> &[&str] {
//         &["echo"]
//     }

//     fn enabled(&self) -> bool {
//         true
//     }

//     fn invocation(&self) -> InvocationSpec {
//         InvocationSpec {
//             usage: "echo [args...]".into(),
//             aliases: Vec::new(),
//             allowed_flags: Vec::new(),
//             examples: vec!["echo hello world".into()],
//         }
//     }

//     fn help(&self) -> HelpSpec {
//         HelpSpec {
//             short: "Echo arguments and call context metadata".into(),
//             detailed: "\
// Echo Plugin
//   Prints the parsed argument list and runtime PluginCallContext (run_id, mode, cwd, raw_input).
//   Example: echo test 123"
//                 .into(),
//         }
//     }

//     async fn on_call(
//         &self,
//         args: &[String],
//         ctx: &PluginContext<'_>,
//         call_ctx: &PluginCallContext,
//     ) -> Result<(), String> {
//         let cwd_display = call_ctx.cwd.as_deref().unwrap_or("<none>");
//         ctx.emit_line(&call_ctx.run_id, "stdout", format!("args: {:?}", args));
//         ctx.emit_line(
//             &call_ctx.run_id,
//             "stdout",
//             format!(
//                 "context: run_id={}, mode={}, cwd={}, raw_input={:?}",
//                 call_ctx.run_id, call_ctx.mode, cwd_display, call_ctx.raw_input
//             ),
//         );
//         ctx.emit_done(&call_ctx.run_id, Some(0));
//         Ok(())
//     }
// }

/// 3. Calculator plugin.
pub struct CalculatorPlugin;

inventory::submit! {
    PluginRegistration {
        constructor: || Arc::new(CalculatorPlugin),
    }
}

#[async_trait::async_trait]
impl LauncherPlugin for CalculatorPlugin {
    fn id(&self) -> &str {
        "calculator"
    }

    fn name(&self) -> &str {
        "Calculator"
    }

    fn tier(&self) -> PluginTier {
        PluginTier::BuiltIn
    }

    fn priority(&self) -> i32 {
        10
    }

    fn commands(&self) -> &[&str] {
        &["calc", "="]
    }

    fn enabled(&self) -> bool {
        true
    }

    fn default_config(&self) -> Value {
        json!({ "precision": 6 })
    }

    fn invocation(&self) -> InvocationSpec {
        InvocationSpec {
            usage: "calc <expression>".into(),
            aliases: vec!["=".into()],
            allowed_flags: Vec::new(),
            examples: vec!["calc 2 + 3 * 4".into(), "= (100 - 15) / 5".into()],
        }
    }

    fn help(&self) -> HelpSpec {
        HelpSpec {
            short: "Evaluate arithmetic expressions (+, -, *, /, parentheses)".into(),
            detailed: "\
Calculator Plugin
  Safely evaluates numeric expressions with +, -, *, /, and parentheses.
  Supports decimal precision via scoped config (`precision`).
  Examples:
    calc 12 * (3 + 4)
    = 256 / 16"
                .into(),
        }
    }

    async fn on_call(
        &self,
        args: &[String],
        ctx: &PluginContext<'_>,
        call_ctx: &PluginCallContext,
    ) -> Result<(), String> {
        let expr = args.join(" ");
        if expr.trim().is_empty() {
            ctx.emit_line(
                &call_ctx.run_id,
                "stderr",
                format!("Usage: {}", self.invocation().usage),
            );
            ctx.emit_done(&call_ctx.run_id, Some(1));
            return Ok(());
        }
        let cfg = ctx.config.read_config()?;
        let precision = cfg.get("precision").and_then(Value::as_u64).unwrap_or(6) as usize;
        match eval_math(&expr) {
            Ok(val) => {
                let formatted = format!("{val:.precision$}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string();
                ctx.emit_line(&call_ctx.run_id, "stdout", formatted);
                ctx.emit_done(&call_ctx.run_id, Some(0));
            }
            Err(err) => {
                ctx.emit_line(&call_ctx.run_id, "stderr", err);
                ctx.emit_done(&call_ctx.run_id, Some(1));
            }
        }
        Ok(())
    }
}

fn eval_math(input: &str) -> Result<f64, String> {
    struct Parser<'a> {
        s: &'a str,
        pos: usize,
    }
    impl<'a> Parser<'a> {
        fn skip_ws(&mut self) {
            while self.pos < self.s.len() && self.s[self.pos..].starts_with(char::is_whitespace) {
                self.pos += 1;
            }
        }
        fn parse_expr(&mut self) -> Result<f64, String> {
            let mut val = self.parse_term()?;
            loop {
                self.skip_ws();
                if self.s[self.pos..].starts_with('+') {
                    self.pos += 1;
                    val += self.parse_term()?;
                } else if self.s[self.pos..].starts_with('-') {
                    self.pos += 1;
                    val -= self.parse_term()?;
                } else {
                    break;
                }
            }
            Ok(val)
        }
        fn parse_term(&mut self) -> Result<f64, String> {
            let mut val = self.parse_factor()?;
            loop {
                self.skip_ws();
                if self.s[self.pos..].starts_with('*') {
                    self.pos += 1;
                    val *= self.parse_factor()?;
                } else if self.s[self.pos..].starts_with('/') {
                    self.pos += 1;
                    let rhs = self.parse_factor()?;
                    if rhs == 0.0 {
                        return Err("Division by zero".into());
                    }
                    val /= rhs;
                } else {
                    break;
                }
            }
            Ok(val)
        }
        fn parse_factor(&mut self) -> Result<f64, String> {
            self.skip_ws();
            if self.s[self.pos..].starts_with('(') {
                self.pos += 1;
                let v = self.parse_expr()?;
                self.skip_ws();
                if !self.s[self.pos..].starts_with(')') {
                    return Err("Missing closing ')'".into());
                }
                self.pos += 1;
                return Ok(v);
            }
            if self.s[self.pos..].starts_with('-') {
                self.pos += 1;
                return Ok(-self.parse_factor()?);
            }
            let start = self.pos;
            let mut saw_dot = false;
            while self.pos < self.s.len() {
                let b = self.s.as_bytes()[self.pos];
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else if b == b'.' && !saw_dot {
                    saw_dot = true;
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if start == self.pos {
                return Err("Unexpected character in expression".into());
            }
            self.s[start..self.pos]
                .parse::<f64>()
                .map_err(|_| "Invalid number".into())
        }
    }

    let mut p = Parser { s: input, pos: 0 };
    let res = p.parse_expr()?;
    p.skip_ws();
    if p.pos != input.len() {
        return Err("Unexpected trailing input in expression".into());
    }
    Ok(res)
}

/// 4. Unit converter plugin.
pub struct ConvertPlugin;

inventory::submit! {
    PluginRegistration {
        constructor: || Arc::new(ConvertPlugin),
    }
}

#[async_trait::async_trait]
impl LauncherPlugin for ConvertPlugin {
    fn id(&self) -> &str {
        "convert"
    }

    fn name(&self) -> &str {
        "Unit Converter"
    }

    fn tier(&self) -> PluginTier {
        PluginTier::BuiltIn
    }

    fn priority(&self) -> i32 {
        20
    }

    fn commands(&self) -> &[&str] {
        &["convert"]
    }

    fn enabled(&self) -> bool {
        true
    }

    fn invocation(&self) -> InvocationSpec {
        InvocationSpec {
            usage: "convert <value> <from> [to] <to_unit>".into(),
            aliases: Vec::new(),
            allowed_flags: Vec::new(),
            examples: vec!["convert 100 c f".into(), "convert 5 km to mi".into()],
        }
    }

    fn help(&self) -> HelpSpec {
        HelpSpec {
            short: "Convert temperature, distance, and storage units".into(),
            detailed: "\
Unit Converter Plugin
  Supported units: c, f, k (temperature), km, mi (distance), mb, gb (storage).
  Examples:
    convert 100 c f
    convert 2048 mb gb"
                .into(),
        }
    }

    async fn on_call(
        &self,
        args: &[String],
        ctx: &PluginContext<'_>,
        call_ctx: &PluginCallContext,
    ) -> Result<(), String> {
        let filtered: Vec<String> = args
            .iter()
            .filter(|a| !a.eq_ignore_ascii_case("to"))
            .map(|a| a.to_lowercase())
            .collect();

        if filtered.len() != 3 {
            ctx.emit_line(
                &call_ctx.run_id,
                "stderr",
                format!("Usage: {}", self.invocation().usage),
            );
            ctx.emit_done(&call_ctx.run_id, Some(1));
            return Ok(());
        }

        let val: f64 = match filtered[0].parse() {
            Ok(v) => v,
            Err(_) => {
                ctx.emit_line(&call_ctx.run_id, "stderr", "Invalid numeric value.");
                ctx.emit_done(&call_ctx.run_id, Some(1));
                return Ok(());
            }
        };

        let converted = match (filtered[1].as_str(), filtered[2].as_str()) {
            ("c", "f") => Some(val * 9.0 / 5.0 + 32.0),
            ("f", "c") => Some((val - 32.0) * 5.0 / 9.0),
            ("c", "k") => Some(val + 273.15),
            ("k", "c") => Some(val - 273.15),
            ("km", "mi") => Some(val * 0.621371),
            ("mi", "km") => Some(val / 0.621371),
            ("mb", "gb") => Some(val / 1024.0),
            ("gb", "mb") => Some(val * 1024.0),
            _ => None,
        };

        match converted {
            Some(out) => {
                ctx.emit_line(
                    &call_ctx.run_id,
                    "stdout",
                    format!("{val} {} = {:.4} {}", filtered[1], out, filtered[2]),
                );
                ctx.emit_done(&call_ctx.run_id, Some(0));
            }
            None => {
                ctx.emit_line(
                    &call_ctx.run_id,
                    "stderr",
                    format!(
                        "Unsupported conversion from '{}' to '{}'.",
                        filtered[1], filtered[2]
                    ),
                );
                ctx.emit_done(&call_ctx.run_id, Some(1));
            }
        }
        Ok(())
    }
}

/// 5. Safe whitelisted `ls` plugin.
pub struct WhitelistedLsPlugin;

inventory::submit! {
    PluginRegistration {
        constructor: || Arc::new(WhitelistedLsPlugin),
    }
}

#[async_trait::async_trait]
impl LauncherPlugin for WhitelistedLsPlugin {
    fn id(&self) -> &str {
        "ls"
    }

    fn name(&self) -> &str {
        "List Directory (Safe)"
    }

    fn tier(&self) -> PluginTier {
        PluginTier::BuiltIn
    }

    fn priority(&self) -> i32 {
        30
    }

    fn commands(&self) -> &[&str] {
        &["ls"]
    }

    fn enabled(&self) -> bool {
        true
    }

    fn invocation(&self) -> InvocationSpec {
        InvocationSpec {
            usage: "ls [path]".into(),
            aliases: Vec::new(),
            allowed_flags: Vec::new(),
            examples: vec!["ls".into(), "ls src".into()],
        }
    }

    fn help(&self) -> HelpSpec {
        HelpSpec {
            short: "List files and directories safely without shell execution".into(),
            detailed: "\
Safe Directory Listing (`ls`)
  Lists directory entries using Rust filesystem APIs (no shell invocation).
  Blocks '..' path traversal.
  Examples:
    ls
    ls src"
                .into(),
        }
    }

    async fn on_call(
        &self,
        args: &[String],
        ctx: &PluginContext<'_>,
        call_ctx: &PluginCallContext,
    ) -> Result<(), String> {
        let target_arg = args.first().map(|s| s.as_str()).unwrap_or(".");
        if target_arg.contains("..") {
            ctx.emit_line(
                &call_ctx.run_id,
                "stderr",
                "Path traversal ('..') is not allowed.",
            );
            ctx.emit_done(&call_ctx.run_id, Some(1));
            return Ok(());
        }

        let base_dir = call_ctx
            .cwd
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(Path::new)
            .unwrap_or_else(|| Path::new("."));

        let target_path = base_dir.join(target_arg);
        match fs::read_dir(&target_path) {
            Ok(entries) => {
                for entry in entries.flatten().take(200) {
                    let file_name = entry.file_name().to_string_lossy().into_owned();
                    let kind = if entry.path().is_dir() {
                        "dir "
                    } else {
                        "file"
                    };
                    ctx.emit_line(&call_ctx.run_id, "stdout", format!("{kind}  {file_name}"));
                }
                ctx.emit_done(&call_ctx.run_id, Some(0));
            }
            Err(e) => {
                ctx.emit_line(&call_ctx.run_id, "stderr", format!("ls error: {e}"));
                ctx.emit_done(&call_ctx.run_id, Some(1));
            }
        }
        Ok(())
    }
}

/// 6. Legacy `shell` plugin — internally disabled (`enabled() -> false`) and safe.
pub struct DisabledShellPlugin;

inventory::submit! {
    PluginRegistration {
        constructor: || Arc::new(DisabledShellPlugin),
    }
}

#[async_trait::async_trait]
impl LauncherPlugin for DisabledShellPlugin {
    fn id(&self) -> &str {
        "shell"
    }

    fn name(&self) -> &str {
        "Legacy Shell (Disabled)"
    }

    fn tier(&self) -> PluginTier {
        PluginTier::BuiltIn
    }

    fn priority(&self) -> i32 {
        90
    }

    fn commands(&self) -> &[&str] {
        &[]
    }

    fn enabled(&self) -> bool {
        false
    }

    fn invocation(&self) -> InvocationSpec {
        InvocationSpec {
            usage: "(disabled)".into(),
            aliases: Vec::new(),
            allowed_flags: Vec::new(),
            examples: Vec::new(),
        }
    }

    fn help(&self) -> HelpSpec {
        HelpSpec {
            short: "Disabled legacy shell plugin".into(),
            detailed: "Legacy shell execution is disabled by default.".into(),
        }
    }

    async fn on_call(
        &self,
        _args: &[String],
        ctx: &PluginContext<'_>,
        call_ctx: &PluginCallContext,
    ) -> Result<(), String> {
        ctx.emit_line(&call_ctx.run_id, "stderr", "Shell plugin is disabled.");
        ctx.emit_done(&call_ctx.run_id, Some(1));
        Ok(())
    }
}
