use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Weak};

use ardia_shell::{HostModule, Signature};
use ardia_state::model::{EffectiveLayout, TabPin};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, ProfileId, WindowId};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};

use super::browser::{focused_window, tab_info};
use super::{PluginCtx, STOPPED, options_arg};

pub const MODULE: &str = "ardia/state";

fn effective_layout_name(layout: EffectiveLayout) -> &'static str {
    match layout {
        EffectiveLayout::TopStrip => "topStrip",
        EffectiveLayout::Sidebar => "sidebar",
        EffectiveLayout::ArcSidebar => "arcSidebar",
    }
}

fn window_visible(state: &BrowserState, window: &WindowId, private_windows: bool) -> bool {
    state.window(window.as_str()).is_some_and(|listed| {
        let private = listed.kind == WindowKind::Incognito || listed.profile_id.is_incognito();
        matches!(
            listed.kind,
            WindowKind::Main | WindowKind::LittleArdia | WindowKind::Incognito
        ) && (private_windows || !private)
    })
}

fn serialize_tab(state: &BrowserState, tab: &ardia_state::tabs::Tab) -> Value {
    let mut obj = serde_json::to_value(tab).unwrap_or_else(|_| json!({}));
    if let Some(map) = obj.as_object_mut() {
        map.insert(
            "groupId".into(),
            state
                .group_of(tab.id.as_str())
                .map_or(Value::Null, |g| Value::String(g.id.to_string())),
        );
        map.insert(
            "splitId".into(),
            state
                .split_of(tab.id.as_str())
                .map_or(Value::Null, |s| Value::String(s.id.to_string())),
        );
        map.insert(
            "active".into(),
            Value::Bool(
                state
                    .active_tab(tab.window_id.as_str())
                    .is_some_and(|active| active.id == tab.id),
            ),
        );
        map.insert("private".into(), Value::Bool(tab.profile_id.is_incognito()));
        map.insert(
            "live".into(),
            json!({
                "loading": tab.live.loading,
                "progress": tab.live.progress,
                "canGoBack": tab.live.can_go_back,
                "canGoForward": tab.live.can_go_forward,
                "audible": tab.live.audible,
                "discarded": tab.live.discarded,
                "unreadCount": tab.live.unread_count,
                "blockedRequests": tab.live.blocked_requests,
                "fullscreen": tab.live.fullscreen,
                "peek": tab.live.peek,
            }),
        );
    }
    obj
}

pub fn state_snapshot(
    state: &BrowserState,
    private_windows: bool,
    include: Option<&BTreeSet<String>>,
) -> Value {
    let wants = |slice: &str| include.is_none_or(|set| set.contains(slice));
    let mut out = Map::new();
    let visible_windows: Vec<&WindowId> = state
        .window_order
        .iter()
        .filter(|id| window_visible(state, id, private_windows))
        .collect();
    let visible_window_set: BTreeSet<&str> = visible_windows.iter().map(|id| id.as_str()).collect();
    if wants("windowOrder") || wants("windows") {
        out.insert(
            "windowOrder".into(),
            Value::Array(
                visible_windows
                    .iter()
                    .map(|id| Value::String(id.to_string()))
                    .collect(),
            ),
        );
    }
    if wants("focusOrder") || wants("windows") {
        out.insert(
            "focusOrder".into(),
            Value::Array(
                state
                    .focus_order
                    .iter()
                    .filter(|id| visible_window_set.contains(id.as_str()))
                    .map(|id| Value::String(id.to_string()))
                    .collect(),
            ),
        );
    }
    if wants("windows") {
        let mut windows = Map::new();
        for id in &visible_windows {
            if let Some(window) = state.window(id.as_str()) {
                let mut val = serde_json::to_value(window.as_ref()).unwrap_or_else(|_| json!({}));
                if let Some(map) = val.as_object_mut() {
                    map.insert(
                        "activeTabId".into(),
                        state
                            .active_tab(window.id.as_str())
                            .map_or(Value::Null, |t| Value::String(t.id.to_string())),
                    );
                    map.insert(
                        "sidebarShown".into(),
                        Value::Bool(state.sidebar_shown(window.id.as_str())),
                    );
                    map.insert(
                        "effectiveLayout".into(),
                        Value::String(
                            effective_layout_name(state.effective_layout(window.id.as_str()))
                                .to_owned(),
                        ),
                    );
                }
                windows.insert(id.to_string(), val);
            }
        }
        out.insert("windows".into(), Value::Object(windows));
    }
    if wants("tabs") {
        let mut tabs = Map::new();
        for tab in state.tabs.values() {
            if visible_window_set.contains(tab.window_id.as_str()) {
                tabs.insert(tab.id.to_string(), serialize_tab(state, tab));
            }
        }
        out.insert("tabs".into(), Value::Object(tabs));
    }
    if wants("groups") {
        let mut groups = Map::new();
        for (id, group) in state.groups.iter() {
            if visible_window_set.contains(group.window_id.as_str()) {
                groups.insert(
                    id.to_string(),
                    serde_json::to_value(group.as_ref()).unwrap_or(Value::Null),
                );
            }
        }
        out.insert("groups".into(), Value::Object(groups));
    }
    if wants("splits") {
        let mut splits = Map::new();
        for (id, split) in state.splits.iter() {
            if visible_window_set.contains(split.window_id.as_str()) {
                splits.insert(
                    id.to_string(),
                    serde_json::to_value(split.as_ref()).unwrap_or(Value::Null),
                );
            }
        }
        out.insert("splits".into(), Value::Object(splits));
    }
    if wants("profiles") {
        let mut profiles = Map::new();
        for (id, profile) in state.profiles.iter() {
            if private_windows || !id.is_incognito() {
                profiles.insert(
                    id.to_string(),
                    serde_json::to_value(profile.as_ref()).unwrap_or(Value::Null),
                );
            }
        }
        out.insert("profiles".into(), Value::Object(profiles));
        out.insert(
            "profileOrder".into(),
            Value::Array(
                state
                    .profile_order
                    .iter()
                    .filter(|id| private_windows || !id.is_incognito())
                    .map(|id| Value::String(id.to_string()))
                    .collect(),
            ),
        );
    }
    if wants("settings") {
        out.insert(
            "settings".into(),
            serde_json::to_value(state.settings.to_fields()).unwrap_or(Value::Null),
        );
    }
    if wants("downloads") {
        let downloads: Vec<_> = state
            .downloads
            .items()
            .iter()
            .filter(|download| private_windows || !download.is_private())
            .collect();
        out.insert(
            "downloads".into(),
            serde_json::to_value(downloads).unwrap_or(Value::Null),
        );
    }
    if wants("bookmarks") {
        let mut bookmarks = Map::new();
        for (profile, tree) in state.bookmarks.iter() {
            if private_windows || !ProfileId::new(profile).is_incognito() {
                bookmarks.insert(profile.clone(), tree.to_value());
            }
        }
        out.insert("bookmarks".into(), Value::Object(bookmarks));
    }
    if wants("history") {
        let mut history = Map::new();
        for (profile, entries) in state.history.iter() {
            if private_windows || !ProfileId::new(profile).is_incognito() {
                let rows: Vec<_> = entries.entries().collect();
                history.insert(
                    profile.clone(),
                    serde_json::to_value(rows).unwrap_or(Value::Null),
                );
            }
        }
        out.insert("history".into(), Value::Object(history));
    }
    if wants("closed") {
        let tabs: Vec<_> = state
            .closed
            .tabs
            .iter()
            .filter(|entry| private_windows || !entry.tab.profile_id.is_incognito())
            .collect();
        let windows: Vec<_> = state
            .closed
            .windows
            .iter()
            .filter(|entry| {
                private_windows
                    || (!entry
                        .window
                        .profile_id
                        .as_ref()
                        .is_some_and(|profile| profile.is_incognito())
                        && !entry
                            .tabs
                            .iter()
                            .any(|tab| tab.snapshot.profile_id.is_incognito()))
            })
            .collect();
        let groups: Vec<_> = state
            .closed
            .groups
            .iter()
            .filter(|entry| {
                private_windows || !entry.tabs.iter().any(|tab| tab.profile_id.is_incognito())
            })
            .collect();
        let deleted_groups: Vec<_> = state
            .closed
            .deleted_groups
            .iter()
            .filter(|entry| {
                private_windows || !entry.tabs.iter().any(|tab| tab.profile_id.is_incognito())
            })
            .collect();
        let cleaned_tabs: Vec<_> = state
            .closed
            .cleaned_tabs
            .iter()
            .filter(|entry| private_windows || !entry.tab.profile_id.is_incognito())
            .collect();
        out.insert(
            "closed".into(),
            json!({
                "tabs": tabs,
                "windows": windows,
                "groups": groups,
                "deletedGroups": deleted_groups,
                "cleanedTabs": cleaned_tabs,
            }),
        );
    }
    Value::Object(out)
}

pub fn window_layout(
    state: &BrowserState,
    window_id: Option<&str>,
    private_windows: bool,
) -> Result<Value, String> {
    let target = match window_id {
        Some(raw) => {
            let id = WindowId::new(raw);
            if !window_visible(state, &id, private_windows) {
                return Err(format!("there's no window {raw}"));
            }
            id
        }
        None => focused_window(state, private_windows)
            .ok_or_else(|| "there's no browser window open".to_owned())?,
    };
    let window = state
        .window(target.as_str())
        .ok_or_else(|| format!("there's no window {target}"))?;
    let mut pinned_tiles = Vec::new();
    let mut pinned_rows = Vec::new();
    let mut tabs = Vec::new();
    for (order, tab_id) in window.tab_ids.iter().enumerate() {
        let Some(tab) = state.tab(tab_id.as_str()) else {
            continue;
        };
        let mut info = tab_info(state, tab_id)
            .map(|i| i.to_json())
            .unwrap_or_else(|| serialize_tab(state, tab));
        if let Some(map) = info.as_object_mut() {
            map.insert("order".into(), json!(order));
        }
        match &tab.pin {
            Some(TabPin::Tile { .. }) => pinned_tiles.push(info.clone()),
            Some(TabPin::Row) => pinned_rows.push(info.clone()),
            None => {}
        }
        tabs.push(info);
    }
    let groups: Vec<Value> = state
        .groups
        .values()
        .filter(|group| group.window_id == window.id)
        .map(|group| serde_json::to_value(group.as_ref()).unwrap_or(Value::Null))
        .collect();
    let splits: Vec<Value> = state
        .splits
        .values()
        .filter(|split| split.window_id == window.id)
        .map(|split| serde_json::to_value(split.as_ref()).unwrap_or(Value::Null))
        .collect();
    Ok(json!({
        "windowId": window.id.to_string(),
        "profileId": window.profile_id.to_string(),
        "kind": serde_json::to_value(window.kind).unwrap_or(Value::Null),
        "private": window.kind == WindowKind::Incognito || window.profile_id.is_incognito(),
        "activeTabId": state.active_tab(window.id.as_str()).map(|t| t.id.to_string()),
        "sidebarShown": state.sidebar_shown(window.id.as_str()),
        "effectiveLayout": effective_layout_name(state.effective_layout(window.id.as_str())),
        "pinnedTiles": pinned_tiles,
        "pinnedRows": pinned_rows,
        "groups": groups,
        "splits": splits,
        "tabs": tabs,
    }))
}

#[derive(Default)]
struct StateWatch {
    last: Option<Arc<BrowserState>>,
    history_counts: HashMap<String, usize>,
    profiles: BTreeSet<String>,
}

impl StateWatch {
    fn prime(&mut self, state: &Arc<BrowserState>, private_windows: bool) {
        self.history_counts = state
            .history
            .iter()
            .map(|(profile, history)| (profile.clone(), history.len()))
            .collect();
        self.profiles = state
            .profiles
            .keys()
            .filter(|id| private_windows || !id.is_incognito())
            .map(|id| id.to_string())
            .collect();
        self.last = Some(Arc::clone(state));
    }

    fn diff(
        &mut self,
        state: &Arc<BrowserState>,
        history_deleted_profiles: &[ProfileId],
        private_windows: bool,
    ) -> Vec<(&'static str, Value)> {
        let Some(previous) = self.last.replace(Arc::clone(state)) else {
            self.prime(state, private_windows);
            return Vec::new();
        };
        let mut events = Vec::new();
        let mut topics: Vec<&'static str> = Vec::new();
        let mut changed_tabs = Vec::new();
        let mut removed_tabs = Vec::new();
        if !Arc::ptr_eq(&previous.tabs, &state.tabs) {
            for (id, tab) in state.tabs.iter() {
                if !window_visible(state, &tab.window_id, private_windows) {
                    continue;
                }
                if previous
                    .tabs
                    .get(id)
                    .is_none_or(|old| !Arc::ptr_eq(old, tab))
                {
                    changed_tabs.push(id.to_string());
                }
            }
            for (id, old) in previous.tabs.iter() {
                if window_visible(&previous, &old.window_id, private_windows)
                    && !state.tabs.contains_key(id)
                {
                    removed_tabs.push(id.to_string());
                }
            }
            if !changed_tabs.is_empty() || !removed_tabs.is_empty() {
                topics.push("tabs");
            }
        }
        let mut changed_windows = Vec::new();
        if !Arc::ptr_eq(&previous.windows, &state.windows)
            || !Arc::ptr_eq(&previous.window_order, &state.window_order)
            || !Arc::ptr_eq(&previous.focus_order, &state.focus_order)
        {
            for (id, window) in state.windows.iter() {
                if !window_visible(state, id, private_windows) {
                    continue;
                }
                if previous
                    .windows
                    .get(id)
                    .is_none_or(|old| !Arc::ptr_eq(old, window))
                {
                    changed_windows.push(id.to_string());
                }
            }
            let removed_visible_window = previous.windows.keys().any(|id| {
                window_visible(&previous, id, private_windows) && !state.windows.contains_key(id)
            });
            let visible_order_changed = !previous
                .window_order
                .iter()
                .filter(|id| window_visible(&previous, id, private_windows))
                .eq(state
                    .window_order
                    .iter()
                    .filter(|id| window_visible(state, id, private_windows)));
            let visible_focus_changed = !previous
                .focus_order
                .iter()
                .filter(|id| window_visible(&previous, id, private_windows))
                .eq(state
                    .focus_order
                    .iter()
                    .filter(|id| window_visible(state, id, private_windows)));
            if !changed_windows.is_empty()
                || removed_visible_window
                || visible_order_changed
                || visible_focus_changed
            {
                topics.push("windows");
            }
        }
        let groups_changed = !Arc::ptr_eq(&previous.groups, &state.groups);
        if groups_changed {
            topics.push("groups");
        }
        let splits_changed = !Arc::ptr_eq(&previous.splits, &state.splits);
        if splits_changed {
            topics.push("splits");
        }
        let profiles_changed = !Arc::ptr_eq(&previous.profiles, &state.profiles)
            || !Arc::ptr_eq(&previous.profile_order, &state.profile_order);
        if profiles_changed {
            topics.push("profiles");
        }
        let settings_changed = !Arc::ptr_eq(&previous.settings, &state.settings);
        if settings_changed {
            topics.push("settings");
        }
        let history_changed =
            !Arc::ptr_eq(&previous.history, &state.history) || !history_deleted_profiles.is_empty();
        if history_changed {
            topics.push("history");
        }
        let bookmarks_changed = !Arc::ptr_eq(&previous.bookmarks, &state.bookmarks);
        if bookmarks_changed {
            topics.push("bookmarks");
        }
        let downloads_changed = !Arc::ptr_eq(&previous.downloads, &state.downloads);
        if downloads_changed {
            topics.push("downloads");
        }
        let closed_changed = !Arc::ptr_eq(&previous.closed, &state.closed);
        if closed_changed {
            topics.push("closed");
        }
        if !topics.is_empty() {
            events.push((
                "changed",
                json!({
                    "topics": topics,
                    "changedTabs": changed_tabs,
                    "removedTabs": removed_tabs,
                    "changedWindows": changed_windows,
                    "groupsChanged": groups_changed,
                    "splitsChanged": splits_changed,
                    "profilesChanged": profiles_changed,
                    "settingsChanged": settings_changed,
                    "historyChanged": history_changed,
                    "bookmarksChanged": bookmarks_changed,
                    "downloadsChanged": downloads_changed,
                    "closedChanged": closed_changed,
                }),
            ));
        }
        if history_changed {
            let mut emitted_engine: BTreeSet<String> = BTreeSet::new();
            for profile in history_deleted_profiles {
                if !private_windows && profile.is_incognito() {
                    continue;
                }
                let engine = state.engine_profile(profile);
                if emitted_engine.insert(engine.clone()) {
                    let before = self.history_counts.get(&engine).copied().unwrap_or(0);
                    let now = state
                        .history
                        .get(&engine)
                        .map_or(0, |history| history.len());
                    events.push((
                        "historyDeleted",
                        json!({
                            "profile": engine,
                            "beforeCount": before,
                            "afterCount": now,
                            "cleared": now == 0,
                        }),
                    ));
                }
            }
            for (profile, history) in state.history.iter() {
                if emitted_engine.contains(profile) {
                    continue;
                }
                let before = self.history_counts.get(profile).copied().unwrap_or(0);
                let now = history.len();
                if now < before {
                    events.push((
                        "historyDeleted",
                        json!({
                            "profile": profile,
                            "beforeCount": before,
                            "afterCount": now,
                            "cleared": now == 0,
                        }),
                    ));
                }
            }
            for (profile, before) in &self.history_counts {
                if emitted_engine.contains(profile) {
                    continue;
                }
                if *before > 0 && !state.history.contains_key(profile) {
                    events.push((
                        "historyDeleted",
                        json!({
                            "profile": profile,
                            "beforeCount": before,
                            "afterCount": 0,
                            "cleared": true,
                        }),
                    ));
                }
            }
            self.history_counts = state
                .history
                .iter()
                .map(|(profile, history)| (profile.clone(), history.len()))
                .collect();
        }
        if profiles_changed {
            let current: BTreeSet<String> = state
                .profiles
                .keys()
                .filter(|id| private_windows || !id.is_incognito())
                .map(|id| id.to_string())
                .collect();
            for removed in self.profiles.difference(&current) {
                events.push(("profileDeleted", json!({ "profileId": removed })));
            }
            self.profiles = current;
        }
        events
    }
}

fn watch_state(ctx: &Arc<PluginCtx>) {
    let private_windows = ctx.effective.private_windows;
    let watch = Arc::new(Mutex::new(StateWatch::default()));
    if let Some(state) = ctx.env.state() {
        watch.lock().prime(&state, private_windows);
    }
    let weak: Weak<PluginCtx> = Arc::downgrade(ctx);
    let guard = ctx.env.watch_updates(Box::new(move |update| {
        let Some(ctx) = weak.upgrade() else {
            return;
        };
        if !ctx.alive() {
            return;
        }
        let events = watch.lock().diff(
            &update.state,
            &update.history_deleted_profiles,
            private_windows,
        );
        for (name, payload) in events {
            ctx.emit(MODULE, name, &payload);
        }
    }));
    if let Some(guard) = guard {
        ctx.teardown.on_close(Box::new(move || drop(guard)));
    }
}

pub fn module(ctx: &Arc<PluginCtx>) -> HostModule {
    module_with_watch(ctx, true)
}

pub fn module_with_watch(ctx: &Arc<PluginCtx>, watch: bool) -> HostModule {
    if watch {
        watch_state(ctx);
    }
    let snap_ctx = Arc::clone(ctx);
    let layout_ctx = Arc::clone(ctx);
    let since_ctx = Arc::clone(ctx);
    let cursor_ctx = Arc::clone(ctx);
    let version_ctx = Arc::clone(ctx);
    HostModule::new(MODULE)
        .doc("Full Ardia browser state snapshots, window layouts, durable event catch-up, and commit delta events.")
        .sync_fn(
            "snapshot",
            Signature::new()
                .opt_param("options", "{ include?: string[] }")
                .returns("Record<string, unknown>"),
            move |args| {
                let state = snap_ctx.env.state().ok_or(STOPPED)?;
                let options = options_arg(&args, 0);
                let include: Option<BTreeSet<String>> = options
                    .get("include")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    });
                snap_ctx.audit.record("state", "snapshot");
                Ok(state_snapshot(
                    &state,
                    snap_ctx.effective.private_windows,
                    include.as_ref(),
                ))
            },
        )
        .sync_fn(
            "windowLayout",
            Signature::new()
                .opt_param("windowId", "string")
                .returns("Record<string, unknown>"),
            move |args| {
                let state = layout_ctx.env.state().ok_or(STOPPED)?;
                let window_id = args.first().and_then(Value::as_str);
                layout_ctx.audit.record(
                    "state",
                    &format!("windowLayout {}", window_id.unwrap_or("focused")),
                );
                window_layout(&state, window_id, layout_ctx.effective.private_windows)
            },
        )
        .sync_fn(
            "eventsSince",
            Signature::new()
                .opt_param("cursor", "number")
                .opt_param("options", "{ limit?: number; types?: string[] }")
                .returns("{ events: Array<{ seq: number; atMs: number; type: string; payload: unknown }>; nextCursor: number; latestCursor: number; truncated: boolean }"),
            move |args| {
                let cursor = args.first().and_then(Value::as_u64).unwrap_or(0);
                let options = options_arg(&args, 1);
                let limit = options
                    .get("limit")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize)
                    .unwrap_or(super::super::event_journal::DEFAULT_SINCE_LIMIT);
                let types: Option<BTreeSet<String>> = options
                    .get("types")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    });
                since_ctx
                    .audit
                    .record("state", &format!("eventsSince {cursor}"));
                Ok(since_ctx.journal.since(cursor, limit, types.as_ref()))
            },
        )
        .sync_fn(
            "latestCursor",
            Signature::new().returns("number"),
            move |_| {
                cursor_ctx.audit.record("state", "latestCursor");
                Ok(json!(cursor_ctx.journal.latest_cursor()))
            },
        )
        .sync_fn(
            "apiVersion",
            Signature::new().returns("number"),
            move |_| {
                version_ctx.audit.record("state", "apiVersion");
                Ok(json!(super::super::manifest::HOST_API_VERSION))
            },
        )
        .event(
            "changed",
            "{ topics: string[]; changedTabs: string[]; removedTabs: string[]; changedWindows: string[]; groupsChanged: boolean; splitsChanged: boolean; profilesChanged: boolean; settingsChanged: boolean; historyChanged: boolean; bookmarksChanged: boolean; downloadsChanged: boolean; closedChanged: boolean }",
        )
        .event(
            "historyDeleted",
            "{ profile: string; beforeCount: number; afterCount: number; cleared: boolean }",
        )
        .event("profileDeleted", "{ profileId: string }")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::closed::{
        ClosedGroup, ClosedGroupHeader, ClosedKind, ClosedTab, ClosedWindow, ClosedWindowFrame,
        ClosedWindowTab,
    };
    use ardia_state::ids::{EntryId, GroupId, TabId};
    use ardia_state::tabs::TabSnapshot;

    fn tab_snap(profile: &str, url: &str) -> TabSnapshot {
        serde_json::from_value(json!({
            "url": url,
            "title": url,
            "profileId": profile,
        }))
        .unwrap()
    }

    #[test]
    fn closed_slice_filters_incognito_entries_unless_private_windows_granted() {
        let mut state = BrowserState::default();
        let private_profile =
            ProfileId::incognito(&WindowId::new("w2"), &ProfileId::default_profile());
        let closed = Arc::make_mut(&mut state.closed);
        closed.tabs.push(ClosedTab {
            kind: ClosedKind::Tab,
            id: EntryId::new("c-normal"),
            tab: tab_snap("default", "https://public.example"),
            tab_id: Some(TabId::new("t1")),
            restore_from: None,
            close_batch: None,
            window_id: WindowId::new("w1"),
            index: 0,
            profile_index: None,
            group: None,
            parents: Vec::new(),
            closed_at: 1,
            pinned_tile: false,
            pin_key: None,
            small: false,
            extra: Default::default(),
        });
        closed.tabs.push(ClosedTab {
            kind: ClosedKind::Tab,
            id: EntryId::new("c-priv"),
            tab: tab_snap(private_profile.as_str(), "https://secret.example"),
            tab_id: Some(TabId::new("t2")),
            restore_from: None,
            close_batch: None,
            window_id: WindowId::new("w2"),
            index: 0,
            profile_index: None,
            group: None,
            parents: Vec::new(),
            closed_at: 2,
            pinned_tile: false,
            pin_key: None,
            small: false,
            extra: Default::default(),
        });
        closed.windows.push(ClosedWindow {
            kind: ClosedKind::Window,
            id: EntryId::new("cw-priv"),
            window: ClosedWindowFrame {
                profile_id: Some(private_profile.clone()),
                ..ClosedWindowFrame::default()
            },
            tabs: vec![ClosedWindowTab {
                snapshot: tab_snap(private_profile.as_str(), "https://secret-win.example"),
                tab_id: None,
                active: false,
            }],
            groups: Vec::new(),
            splits: None,
            closed_at: 3,
            last_window: false,
            active_pin: None,
            extra: Default::default(),
        });
        closed.groups.push(ClosedGroup {
            kind: ClosedKind::Group,
            id: EntryId::new("cg-priv"),
            group: ClosedGroupHeader {
                id: GroupId::new("g1"),
                name: "Private".into(),
                icon: None,
                color: None,
                pinned: false,
                parent_id: None,
            },
            tabs: vec![tab_snap(
                private_profile.as_str(),
                "https://secret-group.example",
            )],
            tab_ids: None,
            nested: Vec::new(),
            window_id: WindowId::new("w2"),
            index: 0,
            profile_index: None,
            closed_at: 4,
            extra: Default::default(),
        });

        let mut include = BTreeSet::new();
        include.insert("closed".to_owned());
        let filtered = state_snapshot(&state, false, Some(&include));
        assert_eq!(filtered["closed"]["tabs"].as_array().unwrap().len(), 1);
        assert_eq!(
            filtered["closed"]["tabs"][0]["tab"]["url"],
            json!("https://public.example")
        );
        assert!(filtered["closed"]["windows"].as_array().unwrap().is_empty());
        assert!(filtered["closed"]["groups"].as_array().unwrap().is_empty());

        let granted = state_snapshot(&state, true, Some(&include));
        assert_eq!(granted["closed"]["tabs"].as_array().unwrap().len(), 2);
        assert_eq!(granted["closed"]["windows"].as_array().unwrap().len(), 1);
        assert_eq!(granted["closed"]["groups"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn incognito_only_focus_changes_do_not_notify_non_private_watchers() {
        let store = ardia_state::BrowserStore::in_memory(
            BrowserState::default(),
            ardia_state::IdGen::with_launch("state-watch-incog"),
        );
        let profile = ProfileId::default_profile();
        store
            .dispatch(ardia_state::Action::CreateProfileAs {
                id: profile.clone(),
                name: "Default".into(),
                color: None,
                icon: None,
            })
            .unwrap();
        let _public = store
            .dispatch(ardia_state::Action::OpenWindow {
                kind: WindowKind::Main,
                profile: Some(profile),
                url: None,
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        let incog_a = store
            .dispatch(ardia_state::Action::OpenWindow {
                kind: WindowKind::Incognito,
                profile: None,
                url: None,
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        let incog_b = store
            .dispatch(ardia_state::Action::OpenWindow {
                kind: WindowKind::Incognito,
                profile: None,
                url: None,
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        let mut restricted = StateWatch::default();
        let mut private_ok = StateWatch::default();
        let snap = store.snapshot();
        restricted.prime(&snap, false);
        private_ok.prime(&snap, true);

        store
            .dispatch(ardia_state::Action::FocusWindow { window: incog_a })
            .unwrap();
        let snap_a = store.snapshot();
        assert!(restricted.diff(&snap_a, &[], false).is_empty());
        assert!(!private_ok.diff(&snap_a, &[], true).is_empty());

        store
            .dispatch(ardia_state::Action::FocusWindow { window: incog_b })
            .unwrap();
        let snap_b = store.snapshot();
        assert!(restricted.diff(&snap_b, &[], false).is_empty());
        assert!(!private_ok.diff(&snap_b, &[], true).is_empty());
    }
}
