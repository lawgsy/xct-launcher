use std::sync::Arc;

use crate::plugins::{
    HelpSpec, InvocationSpec, LauncherPlugin, PluginCallContext, PluginContext,
    PluginRegistration, PluginTier,
};

pub struct EchoPlugin;

inventory::submit! {
    PluginRegistration {
        constructor: || Arc::new(EchoPlugin),
    }
}

#[async_trait::async_trait]
impl LauncherPlugin for EchoPlugin {
    fn id(&self) -> &str {
        "echo"
    }

    fn name(&self) -> &str {
        "Echo"
    }

    fn tier(&self) -> PluginTier {
        PluginTier::BuiltIn
    }

    fn priority(&self) -> i32 {
        15
    }

    fn commands(&self) -> &[&str] {
        &["echo"]
    }

    fn enabled(&self) -> bool {
        false
    }

    fn invocation(&self) -> InvocationSpec {
        InvocationSpec {
            usage: "echo [args...]".into(),
            aliases: Vec::new(),
            allowed_flags: Vec::new(),
            examples: vec!["echo hello world".into()],
        }
    }

    fn help(&self) -> HelpSpec {
        HelpSpec {
            short: "Echo arguments and call context metadata".into(),
            detailed: "\
Echo Plugin
  Prints the parsed argument list and runtime PluginCallContext (run_id, mode, cwd, raw_input).
  Example: echo test 123"
                .into(),
        }
    }

    async fn on_call(
        &self,
        args: &[String],
        ctx: &PluginContext<'_>,
        call_ctx: &PluginCallContext,
    ) -> Result<(), String> {
        let cwd_display = call_ctx.cwd.as_deref().unwrap_or("<none>");
        ctx.emit_line(&call_ctx.run_id, "stdout", format!("args: {:?}", args));
        ctx.emit_line(
            &call_ctx.run_id,
            "stdout",
            format!(
                "context: run_id={}, mode={}, cwd={}, raw_input={:?}",
                call_ctx.run_id, call_ctx.mode, cwd_display, call_ctx.raw_input
            ),
        );
        ctx.emit_done(&call_ctx.run_id, Some(0));
        Ok(())
    }
}