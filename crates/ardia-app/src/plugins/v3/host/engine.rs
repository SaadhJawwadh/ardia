use std::sync::Arc;

use ardia_shell::{HostModule, Signature};
use serde_json::{Value, json};

use super::{PluginCtx, STOPPED, options_arg, text_arg};

pub const MODULE: &str = "ardia/engine";

const CORE_ENGINE_SERVICES: &[&str] = &[
    "ac_battery_saver",
    "ac_bookmarks_apply",
    "ac_bookmarks_tree",
    "ac_bookmarks_watch",
    "ac_browsing_data_clear",
    "ac_components_list",
    "ac_downloads_list",
    "ac_downloads_settings",
    "ac_favicons_get",
    "ac_favicons_peek",
    "ac_favicons_set",
    "ac_history_add",
    "ac_history_delete_urls",
    "ac_history_import",
    "ac_history_query",
    "ac_history_watch",
    "ac_memory_saver",
    "ac_memory_trim",
    "ac_registrable_domains",
    "ac_search_engines_list",
    "ac_site_data_clear",
    "ac_tab_diagnostics",
    "ac_tab_history_generation",
    "ac_tab_restore_forget",
    "ac_tab_restore_tag",
    "ac_tab_restore_take",
    "ac_tabs_group",
    "ac_tabs_last_tab_policy",
    "ac_tabs_watch",
    "ac_task_manager_open",
    "ac_tasks_list",
    "ac_zoom_default",
    "ac_zoom_list",
    "ac_zoom_set",
];

const EXTENSION_ENGINE_SERVICES: &[&str] = &[
    "ac_extensions_configure",
    "ac_extensions_install",
    "ac_extensions_install_crx",
    "ac_extensions_list",
    "ac_extensions_load_health",
    "ac_extensions_reload",
    "ac_extensions_set_enabled",
    "ac_extensions_sync_apply",
    "ac_extensions_sync_state",
    "ac_extensions_uninstall",
    "ac_extensions_watch_actions",
];

fn valid_service(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

pub(crate) fn service_refusal(
    service: &str,
    engine_on: bool,
    extensions_on: bool,
) -> Option<String> {
    if !engine_on {
        return Some("engine services are turned off for this plugin in Settings › Plugins".into());
    }
    if !valid_service(service) {
        return Some("service must be an engine service name".into());
    }
    if CORE_ENGINE_SERVICES.contains(&service) {
        return None;
    }
    if EXTENSION_ENGINE_SERVICES.contains(&service) || service.starts_with("ac_extension_") {
        return (!extensions_on).then(|| format!("{service} requires the extensions grant"));
    }
    Some(format!("{service} isn't an allowed plugin engine service"))
}

fn private_profile_name(profile: &str) -> bool {
    ardia_state::ProfileId::new(profile).is_incognito()
}

pub fn module(ctx: &Arc<PluginCtx>) -> HostModule {
    let call_ctx = Arc::clone(ctx);
    let profiles_ctx = Arc::clone(ctx);
    HostModule::new(MODULE)
        .doc("Calls Ardia's Chromium and WebKit engine services directly.")
        .async_fn(
            "call",
            Signature::new()
                .param("service", "string")
                .opt_param("args", "Record<string, unknown>")
                .opt_param("options", "{ profile?: string }")
                .returns("unknown"),
            move |args, responder| {
                if !call_ctx.alive() {
                    return responder.reject(STOPPED);
                }
                let service = match text_arg(&args, 0, "service") {
                    Ok(service) => service,
                    Err(problem) => return responder.reject(problem),
                };
                if let Some(why) = service_refusal(
                    &service,
                    call_ctx.effective.engine,
                    call_ctx.effective.extensions,
                ) {
                    return responder.reject(why);
                }
                let payload = match args.get(1) {
                    Some(Value::Null) | None => json!({}),
                    Some(value) => value.clone(),
                };
                let options = options_arg(&args, 2);
                let profile = match options.get("profile").and_then(Value::as_str) {
                    Some(profile) if !profile.is_empty() => {
                        if private_profile_name(profile) && !call_ctx.effective.private_windows {
                            return responder.reject(
                                "private windows are turned off for this plugin in Settings › Plugins",
                            );
                        }
                        profile.to_owned()
                    }
                    _ => match call_ctx
                        .env
                        .extension_profiles()
                        .into_iter()
                        .find(|p| call_ctx.effective.private_windows || !private_profile_name(p))
                    {
                        Some(profile) => profile,
                        None => return responder.reject("no engine profile is loaded"),
                    },
                };
                call_ctx
                    .audit
                    .record("engine", &format!("{service} ({profile})"));
                call_ctx.env.engine_call(
                    &profile,
                    &service,
                    payload,
                    Box::new(move |outcome| match outcome {
                        Ok(value) => responder.resolve(value),
                        Err(problem) => responder.reject(problem),
                    }),
                );
            },
        )
        .sync_fn(
            "profiles",
            Signature::new().returns("string[]"),
            move |_| {
                if !profiles_ctx.effective.engine {
                    return Err(
                        "engine services are turned off for this plugin in Settings › Plugins"
                            .into(),
                    );
                }
                profiles_ctx.audit.record("engine", "profiles");
                Ok(Value::Array(
                    profiles_ctx
                        .env
                        .extension_profiles()
                        .into_iter()
                        .filter(|p| {
                            profiles_ctx.effective.private_windows || !private_profile_name(p)
                        })
                        .map(Value::String)
                        .collect(),
                ))
            },
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_services_enforce_capability_gates_and_refuse_credentials_and_files() {
        assert!(service_refusal("ac_history_query", true, false).is_none());
        assert!(service_refusal("ac_favicons_get", true, false).is_none());
        assert!(service_refusal("ac_history_query", false, true).is_some());

        assert!(service_refusal("ac_extensions_list", true, false).is_some());
        assert!(service_refusal("ac_extension_storage_get", true, false).is_some());
        assert!(service_refusal("ac_extensions_list", true, true).is_none());
        assert!(service_refusal("ac_extension_storage_get", true, true).is_none());

        for forbidden in [
            "ac_passwords_reveal",
            "ac_passwords_list",
            "ac_autofill_cards",
            "ac_cookies_import",
            "ac_local_storage_read",
            "ac_cli_devtools_open",
            "ac_cli_devtools_send",
            "ac_cli_snapshot",
            "ac_cli_screenshot",
            "ac_cli_control",
            "ac_cli_set_interceptors",
            "ac_cli_devtools_endpoint",
            "ac_downloads_set_settings",
            "ac_downloads_command",
            "ac_search_suggest",
            "ac_search_suggest_stop",
            "ac_bookmarks_export_html",
            "ac_site_settings_set",
            "ac_unknown_service",
        ] {
            assert!(
                service_refusal(forbidden, true, true).is_some(),
                "{forbidden} must be refused"
            );
        }
    }
}
