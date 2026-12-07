use std::sync::Arc;

use ardia_shell::{HostModule, Signature};

use super::PluginCtx;

pub const MODULE: &str = "ardia/theme";
pub const CHANGED: &str = "changed";

pub fn module(ctx: &Arc<PluginCtx>) -> HostModule {
    let theme = Arc::clone(&ctx.theme);
    let dark = Arc::clone(&ctx.theme);
    HostModule::new(MODULE)
        .doc("Ardia's active theme tokens and light or dark mode.")
        .sync_fn(
            "current",
            Signature::new()
                .returns("{ dark: boolean; tokens: Record<string, string>; revision: number }"),
            move |_| Ok(theme.read().to_json()),
        )
        .sync_fn("isDark", Signature::new().returns("boolean"), move |_| {
            Ok(serde_json::Value::Bool(dark.read().dark))
        })
        .event(
            CHANGED,
            "{ dark: boolean; tokens: Record<string, string>; revision: number }",
        )
}
