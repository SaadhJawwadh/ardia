use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, Instant};

use ardia_state::shortcuts::Modifiers;
use gpui::{App, Global};

pub const CHORD_TIMEOUT: Duration = Duration::from_millis(1200);
pub const MAX_CHORD_LEN: usize = 4;
pub const MAX_BINDINGS: usize = 4096;
pub const MAX_BINDINGS_PER_KEY: usize = 64;
pub const MAX_REPORTED_CONFLICTS: usize = 512;
const MAX_CONFLICT_SAT_STEPS: usize = 16_384;
const MAX_SAT_STEPS_PER_CHECK: usize = 4096;
pub const MAX_WHEN_TERMS: usize = 32;
pub const MAX_WHEN_LEN: usize = 1024;
pub const MAX_BINDING_ID_LEN: usize = 256;
pub const MAX_KEYS_LEN: usize = 256;
pub const RECOVERY_ESCAPES: usize = 3;

fn clip_invalid(text: &str) -> String {
    const LIMIT: usize = 128;
    if text.len() <= LIMIT {
        return text.to_owned();
    }
    let mut end = LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Stroke {
    pub mods: Modifiers,
    pub key: String,
}

impl Stroke {
    pub fn new(key: &str) -> Stroke {
        Stroke {
            mods: Modifiers::NONE,
            key: key.to_owned(),
        }
    }

    pub fn parse(text: &str) -> Result<Stroke, KeymapError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(KeymapError::Invalid(clip_invalid(text)));
        }
        let parts: Vec<&str> = if text.len() > 1 && (text.ends_with("++") || text.ends_with("+-")) {
            let (head, tail) = text.split_at(text.len() - 1);
            let mut parts: Vec<&str> = head
                .trim_end_matches(['+', '-'])
                .split(['+', '-'])
                .collect();
            parts.push(tail);
            parts
        } else if text == "+" || text == "-" {
            vec![text]
        } else {
            text.split(['+', '-']).collect()
        };
        let (key, modifiers) = parts
            .split_last()
            .ok_or_else(|| KeymapError::Invalid(clip_invalid(text)))?;
        let mut mods = Modifiers::NONE;
        for modifier in modifiers {
            match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods.control = true,
                "alt" | "option" | "opt" => mods.option = true,
                "shift" => mods.shift = true,
                "cmd" | "command" | "super" | "meta" | "win" | "platform" => mods.command = true,
                "fn" | "function" => mods.function = true,
                "mod" | "secondary" => {
                    if cfg!(target_os = "macos") {
                        mods.command = true
                    } else {
                        mods.control = true
                    }
                }
                _ => return Err(KeymapError::Invalid(clip_invalid(text))),
            }
        }
        let key = normalize_key(key).ok_or_else(|| KeymapError::Invalid(clip_invalid(text)))?;
        Ok(Stroke { mods, key })
    }

    pub fn from_keystroke(keystroke: &gpui::Keystroke) -> Stroke {
        let modifiers = keystroke.modifiers;
        Stroke {
            mods: Modifiers {
                control: modifiers.control,
                option: modifiers.alt,
                shift: modifiers.shift,
                command: modifiers.platform,
                function: modifiers.function,
            },
            key: normalize_key(&keystroke.key).unwrap_or_else(|| keystroke.key.clone()),
        }
    }
}

fn normalize_key(key: &str) -> Option<String> {
    let lower = key.trim().to_ascii_lowercase();
    let named = match lower.as_str() {
        "" => return None,
        "esc" => "escape",
        "return" => "enter",
        "spacebar" | " " => "space",
        "del" => "delete",
        other => other,
    };
    (named.chars().count() <= 16 && !named.chars().any(char::is_whitespace))
        .then(|| named.to_owned())
}

impl fmt::Display for Stroke {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.mods.control, "ctrl"),
            (self.mods.option, "alt"),
            (self.mods.shift, "shift"),
            (self.mods.command, "cmd"),
            (self.mods.function, "fn"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&self.key)
    }
}

pub fn parse_sequence(text: &str) -> Result<Vec<Stroke>, KeymapError> {
    if text.len() > MAX_KEYS_LEN {
        return Err(KeymapError::Invalid(clip_invalid(text)));
    }
    let strokes: Vec<Stroke> = text
        .split_whitespace()
        .map(Stroke::parse)
        .collect::<Result<_, _>>()?;
    if strokes.is_empty() || strokes.len() > MAX_CHORD_LEN {
        return Err(KeymapError::Invalid(clip_invalid(text)));
    }
    Ok(strokes)
}

pub fn sequence_label(strokes: &[Stroke]) -> String {
    strokes
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReservedKey {
    SafeMode,
    EscapeRecovery,
}

pub fn safe_mode_stroke() -> Stroke {
    Stroke {
        mods: Modifiers {
            control: true,
            option: true,
            shift: true,
            command: false,
            function: false,
        },
        key: "s".to_owned(),
    }
}

pub fn reserved(stroke: &Stroke) -> Option<ReservedKey> {
    (*stroke == safe_mode_stroke()).then_some(ReservedKey::SafeMode)
}

#[derive(Clone, Debug, Default)]
pub struct RecoveryWatch {
    escapes: usize,
    last_escape: Option<Instant>,
}

impl RecoveryWatch {
    pub fn note(&mut self, stroke: &Stroke, now: Instant, window: Duration) -> Option<ReservedKey> {
        if let Some(key) = reserved(stroke) {
            self.escapes = 0;
            self.last_escape = None;
            return Some(key);
        }
        if stroke.key != "escape" || stroke.mods != Modifiers::NONE {
            self.escapes = 0;
            self.last_escape = None;
            return None;
        }
        let streak = self
            .last_escape
            .is_some_and(|at| now.saturating_duration_since(at) <= window);
        self.escapes = if streak { self.escapes + 1 } else { 1 };
        self.last_escape = Some(now);
        if self.escapes >= RECOVERY_ESCAPES {
            self.escapes = 0;
            self.last_escape = None;
            return Some(ReservedKey::EscapeRecovery);
        }
        None
    }
}

thread_local! {
    static WINDOW_WATCHES: std::cell::RefCell<std::collections::HashMap<gpui::WindowId, RecoveryWatch>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

pub fn note_recovery_key(
    window: gpui::WindowId,
    stroke: &Stroke,
    now: Instant,
) -> Option<ReservedKey> {
    WINDOW_WATCHES.with_borrow_mut(|watches| {
        watches
            .entry(window)
            .or_default()
            .note(stroke, now, CHORD_TIMEOUT)
    })
}

pub fn forget_recovery_watch(window: gpui::WindowId) {
    WINDOW_WATCHES.with_borrow_mut(|watches| watches.remove(&window));
}

pub const LIVE_CONTEXTS: &[&str] = &["browser"];

pub type CommandSink = std::rc::Rc<dyn Fn(&str, &str, &mut App)>;

#[derive(Default)]
pub struct PluginCommandSink(pub Option<CommandSink>);

impl Global for PluginCommandSink {}

pub fn set_command_sink(sink: Option<CommandSink>, cx: &mut App) {
    cx.set_global(PluginCommandSink(sink));
}

pub fn has_live_bindings(cx: &App) -> bool {
    cx.try_global::<PluginKeymapRegistry>()
        .is_some_and(|registry| !registry.is_empty())
}

pub fn dispatch_live(stroke: Stroke, now: Instant, cx: &mut App) -> bool {
    dispatch_live_in(None, stroke, now, false, cx)
}

pub fn timer_may_fire(
    pending: Option<gpui::WindowId>,
    origin: Option<gpui::WindowId>,
    active: Option<gpui::WindowId>,
) -> bool {
    pending == origin && (origin.is_none() || active == origin)
}

pub fn note_window_activation(window: gpui::WindowId, active: bool, cx: &mut App) {
    let left = cx
        .try_global::<PluginKeymapRegistry>()
        .is_some_and(|registry| registry.left_pending_window(window, active));
    if left {
        cx.global_mut::<PluginKeymapRegistry>().cancel();
    }
}

pub type OwnerFilter = std::rc::Rc<dyn Fn(&str) -> bool>;

pub fn private_window_owners() -> OwnerFilter {
    std::rc::Rc::new(crate::chrome_slots::private_allowed)
}

pub fn dispatch_live_in(
    origin: Option<gpui::WindowId>,
    stroke: Stroke,
    now: Instant,
    private: bool,
    cx: &mut App,
) -> bool {
    if !has_live_bindings(cx) {
        return false;
    }
    let allowed = private.then(private_window_owners);
    let (outcomes, timeout) = {
        let registry = cx.global_mut::<PluginKeymapRegistry>();
        if registry
            .pending_window()
            .is_some_and(|pending| Some(pending) != origin)
        {
            registry.cancel();
        }
        let outcomes = registry.feed_where(stroke, LIVE_CONTEXTS, now, allowed);
        if registry.pending_since.is_some() {
            registry.pending_window = origin;
        }
        (outcomes, registry.timeout())
    };
    let sink = cx
        .try_global::<PluginCommandSink>()
        .and_then(|sink| sink.0.clone());
    let mut consumed = false;
    let mut pending = false;
    for outcome in outcomes {
        match outcome {
            KeyOutcome::Run { owner, command } => {
                consumed = true;
                ardia_telemetry::counts::count("plugin_shortcuts_fired");
                if let Some(sink) = sink.as_ref() {
                    sink(&owner, &command, cx);
                }
            }
            KeyOutcome::Pending => {
                consumed = true;
                pending = true;
            }
            KeyOutcome::Unmatched | KeyOutcome::Reserved(_) => {}
        }
    }
    if pending {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(timeout).await;
            cx.update(|cx| {
                if !cx.has_global::<PluginKeymapRegistry>() {
                    return;
                }
                let active = cx.active_window().map(|handle| handle.window_id());
                let registry = cx.global_mut::<PluginKeymapRegistry>();
                if !timer_may_fire(registry.pending_window(), origin, active) {
                    if registry.pending_window() == origin {
                        registry.cancel();
                    }
                    return;
                }
                let outcome = registry.tick(now + timeout);
                if let Some(KeyOutcome::Run { owner, command }) = outcome {
                    ardia_telemetry::counts::count("plugin_shortcuts_fired");
                    let sink = cx
                        .try_global::<PluginCommandSink>()
                        .and_then(|sink| sink.0.clone());
                    if let Some(sink) = sink.as_ref() {
                        sink(&owner, &command, cx);
                    }
                }
            });
        })
        .detach();
    }
    consumed
}

pub fn chord_starts_with_modifier(keys: &[Stroke]) -> bool {
    keys.first().is_some_and(|first| {
        first.mods.command
            || first.mods.control
            || first.mods.option
            || (first.key.len() >= 2
                && first.key.starts_with('f')
                && first.key[1..]
                    .parse::<u8>()
                    .is_ok_and(|n| (1..=24).contains(&n)))
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyLayer {
    #[default]
    Plugin,
    PluginOverride,
    User,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct When {
    terms: Vec<(bool, String)>,
}

impl When {
    pub fn parse(text: &str) -> Result<When, KeymapError> {
        if text.len() > MAX_WHEN_LEN {
            return Err(KeymapError::Invalid(clip_invalid(text)));
        }
        let mut terms = Vec::new();
        for raw in text.split("&&") {
            if terms.len() >= MAX_WHEN_TERMS {
                return Err(KeymapError::Invalid(clip_invalid(text)));
            }
            let raw = raw.trim();
            let (positive, name) = match raw.strip_prefix('!') {
                Some(name) => (false, name.trim()),
                None => (true, raw),
            };
            let valid = !name.is_empty()
                && name.len() <= 64
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
            if !valid {
                return Err(KeymapError::Invalid(clip_invalid(text)));
            }
            terms.push((positive, name.to_owned()));
        }
        Ok(When { terms })
    }

    pub fn matches(&self, contexts: &[&str]) -> bool {
        self.terms
            .iter()
            .all(|(positive, name)| contexts.contains(&name.as_str()) == *positive)
    }

    fn specificity(&self) -> usize {
        self.terms.len()
    }

    pub fn canonical(&self) -> String {
        let mut terms: Vec<String> = self
            .terms
            .iter()
            .map(|(positive, name)| {
                if *positive {
                    name.clone()
                } else {
                    format!("!{name}")
                }
            })
            .collect();
        terms.sort_unstable();
        terms.dedup();
        terms.join(" && ")
    }

    fn can_overlap(&self, other: &When) -> bool {
        !self.terms.iter().any(|(positive, name)| {
            other.terms.iter().any(|(other_positive, other_name)| {
                name == other_name && positive != other_positive
            })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginBinding {
    pub owner: String,
    pub command: String,
    pub keys: Vec<Stroke>,
    pub when: Option<When>,
    pub layer: KeyLayer,
    pub priority: i32,
}

impl PluginBinding {
    pub fn new(
        owner: impl Into<String>,
        command: impl Into<String>,
        keys: &str,
    ) -> Result<PluginBinding, KeymapError> {
        let owner = owner.into();
        let command = command.into();
        if owner.len() > MAX_BINDING_ID_LEN {
            return Err(KeymapError::Invalid(clip_invalid(&owner)));
        }
        if command.len() > MAX_BINDING_ID_LEN {
            return Err(KeymapError::Invalid(clip_invalid(&command)));
        }
        Ok(PluginBinding {
            owner,
            command,
            keys: parse_sequence(keys)?,
            when: None,
            layer: KeyLayer::Plugin,
            priority: 0,
        })
    }

    pub fn when(mut self, when: &str) -> Result<PluginBinding, KeymapError> {
        self.when = Some(When::parse(when)?);
        Ok(self)
    }

    pub fn layer(mut self, layer: KeyLayer) -> PluginBinding {
        self.layer = layer;
        self
    }

    pub fn priority(mut self, priority: i32) -> PluginBinding {
        self.priority = priority;
        self
    }

    fn active(&self, contexts: &[&str]) -> bool {
        self.when.as_ref().is_none_or(|when| when.matches(contexts))
    }

    fn rank(&self) -> (KeyLayer, i32, usize) {
        (
            self.layer,
            self.priority,
            self.when.as_ref().map_or(0, When::specificity),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapError {
    Invalid(String),
    Reserved(ReservedKey),
    Full,
}

impl fmt::Display for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeymapError::Invalid(text) => write!(f, "{text:?} is not a valid key binding"),
            KeymapError::Reserved(key) => write!(f, "{key:?} is reserved by Ardia"),
            KeymapError::Full => write!(f, "too many plugin key bindings"),
        }
    }
}

impl std::error::Error for KeymapError {}

#[must_use = "a keymap handle removes its binding only when passed to unregister"]
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct KeymapHandle(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    Run { owner: String, command: String },
    Pending,
    Unmatched,
    Reserved(ReservedKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyConflict {
    pub keys: String,
    pub context: Option<String>,
    pub winner: (String, String),
    pub shadowed: Vec<(String, String)>,
    pub prefix: bool,
}

#[derive(Default)]
pub struct PluginKeymapRegistry {
    bindings: Vec<(u64, PluginBinding)>,
    next: u64,
    pending: Vec<Stroke>,
    pending_since: Option<Instant>,
    pending_contexts: Vec<String>,
    pending_window: Option<gpui::WindowId>,
    recovery: RecoveryWatch,
    timeout: Option<Duration>,
    allowed: Option<OwnerFilter>,
}

impl Global for PluginKeymapRegistry {}

impl PluginKeymapRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_timeout(timeout: Duration) -> Self {
        PluginKeymapRegistry {
            timeout: Some(timeout),
            ..Self::default()
        }
    }

    fn timeout(&self) -> Duration {
        self.timeout.unwrap_or(CHORD_TIMEOUT)
    }

    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    pub fn register(&mut self, binding: PluginBinding) -> Result<KeymapHandle, KeymapError> {
        if let Some(key) = binding.keys.iter().find_map(reserved) {
            return Err(KeymapError::Reserved(key));
        }
        if self.bindings.len() >= MAX_BINDINGS {
            return Err(KeymapError::Full);
        }
        let same_key = self
            .bindings
            .iter()
            .filter(|(_, existing)| existing.keys == binding.keys)
            .count();
        if same_key >= MAX_BINDINGS_PER_KEY {
            return Err(KeymapError::Full);
        }
        self.next += 1;
        self.bindings.push((self.next, binding));
        self.cancel();
        Ok(KeymapHandle(self.next))
    }

    pub fn unregister(&mut self, handle: KeymapHandle) -> bool {
        let before = self.bindings.len();
        self.bindings.retain(|(id, _)| *id != handle.0);
        self.cancel();
        self.bindings.len() != before
    }

    pub fn unregister_owner(&mut self, owner: &str) -> usize {
        let before = self.bindings.len();
        self.bindings.retain(|(_, binding)| binding.owner != owner);
        self.cancel();
        before - self.bindings.len()
    }

    pub fn pending(&self) -> &[Stroke] {
        &self.pending
    }

    pub fn cancel(&mut self) {
        self.pending.clear();
        self.pending_since = None;
        self.pending_contexts.clear();
        self.pending_window = None;
    }

    pub fn pending_window(&self) -> Option<gpui::WindowId> {
        self.pending_since.and(self.pending_window)
    }

    pub fn left_pending_window(&self, window: gpui::WindowId, active: bool) -> bool {
        let Some(origin) = self.pending_window() else {
            return false;
        };
        if active {
            origin != window
        } else {
            origin == window
        }
    }

    fn best<'a>(
        &'a self,
        contexts: &[&str],
        keys: &[Stroke],
        exact: bool,
    ) -> Option<&'a PluginBinding> {
        self.bindings
            .iter()
            .filter(|(_, binding)| {
                self.allowed
                    .as_ref()
                    .is_none_or(|allowed| allowed(&binding.owner))
            })
            .filter(|(_, binding)| binding.active(contexts))
            .filter(|(_, binding)| {
                if exact {
                    binding.keys == keys
                } else {
                    binding.keys.len() > keys.len() && binding.keys.starts_with(keys)
                }
            })
            .max_by(|(a_id, a), (b_id, b)| a.rank().cmp(&b.rank()).then(b_id.cmp(a_id)))
            .map(|(_, binding)| binding)
    }

    fn waits_for_chord(&self, contexts: &[&str], keys: &[Stroke]) -> bool {
        let Some(chord) = self.best(contexts, keys, false) else {
            return false;
        };
        self.best(contexts, keys, true)
            .is_none_or(|exact| exact.layer <= chord.layer)
    }

    fn run(binding: &PluginBinding) -> KeyOutcome {
        KeyOutcome::Run {
            owner: binding.owner.clone(),
            command: binding.command.clone(),
        }
    }

    pub fn tick(&mut self, now: Instant) -> Option<KeyOutcome> {
        let since = self.pending_since?;
        if now.saturating_duration_since(since) < self.timeout() {
            return None;
        }
        let keys = std::mem::take(&mut self.pending);
        let contexts = std::mem::take(&mut self.pending_contexts);
        self.pending_since = None;
        self.pending_window = None;
        let contexts: Vec<&str> = contexts.iter().map(String::as_str).collect();
        Some(
            self.best(&contexts, &keys, true)
                .map_or(KeyOutcome::Unmatched, Self::run),
        )
    }

    pub fn feed(&mut self, stroke: Stroke, contexts: &[&str], now: Instant) -> Vec<KeyOutcome> {
        self.feed_where(stroke, contexts, now, None)
    }

    pub fn feed_where(
        &mut self,
        stroke: Stroke,
        contexts: &[&str],
        now: Instant,
        allowed: Option<OwnerFilter>,
    ) -> Vec<KeyOutcome> {
        let timeout = self.timeout();
        if let Some(key) = self.recovery.note(&stroke, now, timeout) {
            self.cancel();
            return vec![KeyOutcome::Reserved(key)];
        }
        let switched = self.allowed.is_some() != allowed.is_some();
        self.allowed = allowed;
        if switched {
            self.cancel();
        }
        let mut out = Vec::new();
        if let Some(timed_out) = self.tick(now) {
            out.push(timed_out);
        }
        let mut keys = std::mem::take(&mut self.pending);
        keys.push(stroke.clone());
        if self.waits_for_chord(contexts, &keys) {
            self.pending = keys;
            self.pending_since = Some(now);
            self.pending_contexts = contexts.iter().map(|c| (*c).to_owned()).collect();
            out.push(KeyOutcome::Pending);
            return out;
        }
        let prior_contexts = std::mem::take(&mut self.pending_contexts);
        self.pending_since = None;
        if let Some(binding) = self.best(contexts, &keys, true) {
            out.push(Self::run(binding));
            return out;
        }
        if keys.len() > 1 {
            let prefix = &keys[..keys.len() - 1];
            let prior_refs: Vec<&str> = prior_contexts.iter().map(String::as_str).collect();
            if let Some(binding) = self.best(&prior_refs, prefix, true) {
                out.push(Self::run(binding));
            }
            let lone = [stroke];
            if self.waits_for_chord(contexts, &lone) {
                self.pending = lone.to_vec();
                self.pending_since = Some(now);
                self.pending_contexts = contexts.iter().map(|c| (*c).to_owned()).collect();
                out.push(KeyOutcome::Pending);
                return out;
            }
            if let Some(binding) = self.best(contexts, &lone, true) {
                out.push(Self::run(binding));
                return out;
            }
        }
        out.push(KeyOutcome::Unmatched);
        out
    }

    pub fn conflicts(&self) -> Vec<KeyConflict> {
        let mut by_keys: HashMap<&[Stroke], Vec<(u64, &PluginBinding)>> = HashMap::new();
        let mut by_prefix: HashMap<&[Stroke], Vec<(u64, &PluginBinding)>> = HashMap::new();
        for (id, binding) in &self.bindings {
            by_keys
                .entry(binding.keys.as_slice())
                .or_default()
                .push((*id, binding));
            for prefix_len in 1..binding.keys.len() {
                by_prefix
                    .entry(&binding.keys[..prefix_len])
                    .or_default()
                    .push((*id, binding));
            }
        }
        let mut found: Vec<FoundConflict> = Vec::new();
        let mut by_group: HashMap<(u64, bool, String, Option<String>), usize> = HashMap::new();
        let mut sat_budget = MAX_CONFLICT_SAT_STEPS;
        'outer: for (id, binding) in &self.bindings {
            let keys = sequence_label(&binding.keys);
            if let Some(same_key) = by_keys.get(binding.keys.as_slice()) {
                for &(other_id, other) in same_key {
                    if other_id == *id {
                        continue;
                    }
                    let Some(overlap) = intersect_when(binding.when.as_ref(), other.when.as_ref())
                    else {
                        continue;
                    };
                    if !outranks((other_id, other), (*id, binding)) {
                        continue;
                    }
                    if sat_budget == 0 {
                        break 'outer;
                    }
                    if !has_uncovered_point(
                        same_key,
                        overlap.as_ref(),
                        (other_id, other),
                        &mut sat_budget,
                    ) {
                        if sat_budget == 0 {
                            break 'outer;
                        }
                        continue;
                    }
                    let context = overlap.as_ref().map(When::canonical);
                    if !note_conflict(
                        &mut found,
                        &mut by_group,
                        (other_id, other),
                        &keys,
                        context,
                        false,
                        (*id, binding),
                    ) {
                        break 'outer;
                    }
                    if sat_budget == 0 {
                        break 'outer;
                    }
                }
            }
            if let Some(candidates) = by_prefix.get(binding.keys.as_slice())
                && let Some(same_key) = by_keys.get(binding.keys.as_slice())
            {
                for &(longer_id, longer) in candidates {
                    let Some(overlap) = intersect_when(binding.when.as_ref(), longer.when.as_ref())
                    else {
                        continue;
                    };
                    if sat_budget == 0 {
                        break 'outer;
                    }
                    if !has_uncovered_point(
                        same_key,
                        overlap.as_ref(),
                        (*id, binding),
                        &mut sat_budget,
                    ) {
                        if sat_budget == 0 {
                            break 'outer;
                        }
                        continue;
                    }
                    let context = overlap.as_ref().map(When::canonical);
                    if !note_conflict(
                        &mut found,
                        &mut by_group,
                        (*id, binding),
                        &keys,
                        context,
                        true,
                        (longer_id, longer),
                    ) {
                        break 'outer;
                    }
                    if sat_budget == 0 {
                        break 'outer;
                    }
                }
            }
        }
        found.into_iter().map(|found| found.conflict).collect()
    }
}

fn has_uncovered_point(
    same_key: &[(u64, &PluginBinding)],
    overlap: Option<&When>,
    candidate: (u64, &PluginBinding),
    sat_budget: &mut usize,
) -> bool {
    if *sat_budget == 0 {
        return true;
    }
    let Some(blockers) = same_key
        .iter()
        .filter(|&&(other_id, other)| outranks((other_id, other), candidate))
        .map(|(_, other)| other.when.as_ref())
        .collect::<Option<Vec<&When>>>()
    else {
        return false;
    };
    let setup_cost = 1 + blockers.len();
    *sat_budget = sat_budget.saturating_sub(setup_cost);
    if *sat_budget == 0 {
        return true;
    }
    uncovered_in(
        overlap.map_or(&[][..], |when| &when.terms),
        &blockers,
        sat_budget,
    )
}

fn uncovered_in(region: &[(bool, String)], blockers: &[&When], sat_budget: &mut usize) -> bool {
    let mut vars: HashMap<&str, usize> = HashMap::new();
    for (_, name) in region
        .iter()
        .chain(blockers.iter().flat_map(|blocker| &blocker.terms))
    {
        let next = vars.len();
        vars.entry(name.as_str()).or_insert(next);
    }
    let mut assignment = vec![None; vars.len()];
    for (positive, name) in region {
        let slot = &mut assignment[vars[name.as_str()]];
        if *slot == Some(!*positive) {
            return false;
        }
        *slot = Some(*positive);
    }
    let clauses: Vec<Vec<(usize, bool)>> = blockers
        .iter()
        .map(|blocker| {
            blocker
                .terms
                .iter()
                .map(|(positive, name)| (vars[name.as_str()], !*positive))
                .collect()
        })
        .collect();
    satisfiable(&clauses, &mut assignment, sat_budget)
}

fn satisfiable(
    clauses: &[Vec<(usize, bool)>],
    assignment: &mut [Option<bool>],
    sat_budget: &mut usize,
) -> bool {
    enum Next {
        Satisfied,
        Conflict,
        Imply(usize, bool),
        Decide(usize, bool),
    }
    let steps = (*sat_budget).min(MAX_SAT_STEPS_PER_CHECK);
    let mut trail: Vec<(usize, bool)> = Vec::new();
    for _ in 0..steps {
        *sat_budget = sat_budget.saturating_sub(1);
        let mut next = Next::Satisfied;
        let mut narrowest = usize::MAX;
        for clause in clauses {
            if clause
                .iter()
                .any(|&(var, positive)| assignment[var] == Some(positive))
            {
                continue;
            }
            let mut open = clause.iter().filter(|&&(var, _)| assignment[var].is_none());
            let Some(&(var, positive)) = open.next() else {
                next = Next::Conflict;
                break;
            };
            match open.count() {
                0 => next = Next::Imply(var, positive),
                rest if rest < narrowest && !matches!(next, Next::Imply(..)) => {
                    narrowest = rest;
                    next = Next::Decide(var, positive);
                }
                _ => {}
            }
        }
        let (var, value, decided) = match next {
            Next::Satisfied => return true,
            Next::Imply(var, value) => (var, value, false),
            Next::Decide(var, value) => (var, value, true),
            Next::Conflict => {
                let Some(flipped) = backtrack(&mut trail, assignment) else {
                    return false;
                };
                flipped
            }
        };
        assignment[var] = Some(value);
        trail.push((var, decided));
    }
    true
}

fn backtrack(
    trail: &mut Vec<(usize, bool)>,
    assignment: &mut [Option<bool>],
) -> Option<(usize, bool, bool)> {
    while let Some((var, decided)) = trail.pop() {
        let tried = assignment[var].take();
        if decided {
            return tried.map(|value| (var, !value, false));
        }
    }
    None
}

struct FoundConflict {
    shadowed: std::collections::HashSet<u64>,
    conflict: KeyConflict,
}

fn outranks(a: (u64, &PluginBinding), b: (u64, &PluginBinding)) -> bool {
    a.1.rank().cmp(&b.1.rank()).then(b.0.cmp(&a.0)).is_gt()
}

fn intersect_when(a: Option<&When>, b: Option<&When>) -> Option<Option<When>> {
    match (a, b) {
        (None, None) => Some(None),
        (Some(only), None) | (None, Some(only)) => Some(Some(only.clone())),
        (Some(a), Some(b)) => a.can_overlap(b).then(|| {
            Some(When {
                terms: a.terms.iter().chain(&b.terms).cloned().collect(),
            })
        }),
    }
}

fn note_conflict(
    found: &mut Vec<FoundConflict>,
    by_group: &mut HashMap<(u64, bool, String, Option<String>), usize>,
    (winner_id, winner): (u64, &PluginBinding),
    keys: &str,
    context: Option<String>,
    prefix: bool,
    (shadowed_id, shadowed): (u64, &PluginBinding),
) -> bool {
    let key = (winner_id, prefix, keys.to_owned(), context.clone());
    if let Some(&slot) = by_group.get(&key) {
        let known = &mut found[slot];
        if known.shadowed.insert(shadowed_id) {
            known
                .conflict
                .shadowed
                .push((shadowed.owner.clone(), shadowed.command.clone()));
        }
        return true;
    }
    if found.len() >= MAX_REPORTED_CONFLICTS {
        return false;
    }
    let slot = found.len();
    let mut shadowed_ids = std::collections::HashSet::new();
    shadowed_ids.insert(shadowed_id);
    found.push(FoundConflict {
        shadowed: shadowed_ids,
        conflict: KeyConflict {
            keys: keys.to_owned(),
            context,
            winner: (winner.owner.clone(), winner.command.clone()),
            shadowed: vec![(shadowed.owner.clone(), shadowed.command.clone())],
            prefix,
        },
    });
    by_group.insert(key, slot);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(
        registry: &mut PluginKeymapRegistry,
        keys: &str,
        contexts: &[&str],
        now: Instant,
    ) -> Vec<KeyOutcome> {
        let mut out = Vec::new();
        for stroke in keys.split_whitespace() {
            out.extend(registry.feed(Stroke::parse(stroke).unwrap(), contexts, now));
        }
        out
    }

    #[test]
    fn a_private_window_passes_keys_through_unless_the_owner_has_the_grant() {
        let mut registry = PluginKeymapRegistry::new();
        let _ = registry
            .register(PluginBinding::new("plugin:withheld", "w.go", "cmd-alt-g").unwrap())
            .unwrap();
        let _ = registry
            .register(PluginBinding::new("plugin:granted", "g.chord", "ctrl-k ctrl-j").unwrap())
            .unwrap();
        let now = Instant::now();
        let stroke = |keys: &str| Stroke::parse(keys).unwrap();
        let only_granted: Option<OwnerFilter> =
            Some(std::rc::Rc::new(|owner: &str| owner == "plugin:granted"));
        assert_eq!(
            registry.feed_where(stroke("cmd-alt-g"), &[], now, only_granted.clone()),
            vec![KeyOutcome::Unmatched],
            "the keystroke falls through, unconsumed"
        );
        assert_eq!(
            registry.feed_where(stroke("ctrl-k"), &[], now, only_granted.clone()),
            vec![KeyOutcome::Pending]
        );
        assert_eq!(
            registry.feed_where(stroke("ctrl-j"), &[], now, only_granted.clone()),
            vec![KeyOutcome::Run {
                owner: "plugin:granted".into(),
                command: "g.chord".into()
            }]
        );
        assert_eq!(
            registry.feed(stroke("cmd-alt-g"), &[], now),
            vec![KeyOutcome::Run {
                owner: "plugin:withheld".into(),
                command: "w.go".into()
            }],
            "normal windows still run it"
        );
        assert_eq!(
            registry.feed(stroke("ctrl-k"), &[], now),
            vec![KeyOutcome::Pending]
        );
        let outcomes = registry.feed_where(stroke("ctrl-j"), &[], now, only_granted);
        assert!(
            !outcomes.contains(&KeyOutcome::Pending),
            "a chord started in another kind of window doesn't carry over: {outcomes:?}"
        );
        let nobody: Option<OwnerFilter> = Some(std::rc::Rc::new(|_: &str| false));
        assert_eq!(
            registry.feed_where(stroke("cmd-alt-g"), &[], now, nobody),
            vec![KeyOutcome::Unmatched]
        );
    }

    #[test]
    fn an_expired_normal_window_chord_never_fires_in_a_private_window() {
        let mut registry = PluginKeymapRegistry::new();
        for (command, keys) in [("w.prefix", "ctrl-k"), ("w.chord", "ctrl-k ctrl-j")] {
            let _ = registry
                .register(PluginBinding::new("plugin:withheld", command, keys).unwrap())
                .unwrap();
        }
        let started = Instant::now();
        let stroke = |keys: &str| Stroke::parse(keys).unwrap();
        assert_eq!(
            registry.feed(stroke("ctrl-k"), &[], started),
            vec![KeyOutcome::Pending]
        );
        let later = started + registry.timeout() + Duration::from_millis(1);
        let nobody: Option<OwnerFilter> = Some(std::rc::Rc::new(|_: &str| false));
        assert_eq!(
            registry.feed_where(stroke("a"), &[], later, nobody.clone()),
            vec![KeyOutcome::Unmatched],
            "the withheld binding doesn't run and the private keystroke passes through"
        );
        assert_eq!(registry.tick(later + registry.timeout()), None);
        assert_eq!(
            registry.feed_where(stroke("ctrl-k"), &[], later, nobody),
            vec![KeyOutcome::Unmatched]
        );
    }

    #[test]
    fn strokes_parse_with_either_separator_and_normalise_names() {
        assert_eq!(
            Stroke::parse("cmd+shift+a").unwrap(),
            Stroke::parse("Cmd-Shift-A").unwrap()
        );
        assert_eq!(Stroke::parse("esc").unwrap().key, "escape");
        assert_eq!(Stroke::parse("ctrl++").unwrap().key, "+");
        assert_eq!(parse_sequence("g t").unwrap().len(), 2);
        assert!(parse_sequence("a b c d e").is_err());
        assert!(Stroke::parse("hyper+a").is_err());
        assert!(When::parse("Editor && !").is_err());
    }

    #[test]
    fn a_higher_layer_exact_key_runs_at_once_over_a_lower_layer_chord() {
        let mut registry = PluginKeymapRegistry::new();
        let _ = registry
            .register(PluginBinding::new("plugin", "goto-tab", "g t").unwrap())
            .unwrap();
        let _ = registry
            .register(
                PluginBinding::new("user", "go", "g")
                    .unwrap()
                    .layer(KeyLayer::User),
            )
            .unwrap();
        let now = Instant::now();
        assert_eq!(
            press(&mut registry, "g", &[], now),
            vec![KeyOutcome::Run {
                owner: "user".into(),
                command: "go".into(),
            }]
        );
        assert!(registry.pending().is_empty());
        assert_eq!(
            press(&mut registry, "t", &[], now),
            vec![KeyOutcome::Unmatched]
        );

        let mut same_layer = PluginKeymapRegistry::new();
        let _ = same_layer
            .register(PluginBinding::new("a", "goto-tab", "g t").unwrap())
            .unwrap();
        let _ = same_layer
            .register(PluginBinding::new("b", "go", "g").unwrap())
            .unwrap();
        assert_eq!(
            press(&mut same_layer, "g", &[], now),
            vec![KeyOutcome::Pending]
        );
        assert_eq!(
            press(&mut same_layer, "t", &[], now),
            vec![KeyOutcome::Run {
                owner: "a".into(),
                command: "goto-tab".into(),
            }]
        );

        let mut higher_chord = PluginKeymapRegistry::new();
        let _ = higher_chord
            .register(
                PluginBinding::new("user", "goto-tab", "g t")
                    .unwrap()
                    .layer(KeyLayer::User),
            )
            .unwrap();
        let _ = higher_chord
            .register(PluginBinding::new("plugin", "go", "g").unwrap())
            .unwrap();
        assert_eq!(
            press(&mut higher_chord, "g", &[], now),
            vec![KeyOutcome::Pending]
        );
    }

    #[test]
    fn the_safe_mode_chord_is_never_bindable_or_shadowed() {
        let mut registry = PluginKeymapRegistry::new();
        assert_eq!(
            registry.register(PluginBinding::new("p", "x", "g ctrl+alt+shift+s").unwrap()),
            Err(KeymapError::Reserved(ReservedKey::SafeMode))
        );
        let _ = registry
            .register(PluginBinding::new("p", "x", "g t").unwrap())
            .unwrap();
        let now = Instant::now();
        assert_eq!(
            press(&mut registry, "g", &[], now),
            vec![KeyOutcome::Pending]
        );
        assert_eq!(
            registry.feed(safe_mode_stroke(), &[], now),
            vec![KeyOutcome::Reserved(ReservedKey::SafeMode)]
        );
        assert!(registry.pending().is_empty());
    }

    #[test]
    fn exact_and_prefix_conflicts_report_independently_and_fn_modifier_round_trips() {
        let mut registry = PluginKeymapRegistry::new();
        let _ = registry
            .register(PluginBinding::new("a", "first", "g").unwrap())
            .unwrap();
        let _ = registry
            .register(PluginBinding::new("b", "second", "g").unwrap())
            .unwrap();
        let _ = registry
            .register(PluginBinding::new("c", "chord", "g t").unwrap())
            .unwrap();
        let conflicts = registry.conflicts();
        assert!(conflicts.iter().any(|c| !c.prefix && c.keys == "g"));
        assert!(conflicts.iter().any(|c| c.prefix
            && c.keys == "g"
            && c.shadowed == vec![("c".into(), "chord".into())]));

        let stroke = Stroke::parse("fn+k").unwrap();
        assert!(stroke.mods.function);
        assert_eq!(stroke.to_string(), "fn+k");
    }

    #[test]
    fn prefix_conflicts_in_disjoint_contexts_are_each_reported() {
        let scoped = |owner: &str, command: &str, keys: &str, when: &str| {
            PluginBinding::new(owner, command, keys)
                .unwrap()
                .when(when)
                .unwrap()
        };
        let mut registry = PluginKeymapRegistry::new();
        for binding in [
            scoped("a", "editor-g", "g", "Editor"),
            scoped("b", "editor-gt", "g t", "Editor"),
            scoped("c", "page-g", "g", "!Editor"),
            scoped("d", "page-gu", "g u", "!Editor"),
            scoped("e", "editor-g-too", "g", "Editor"),
        ] {
            let _ = registry.register(binding).unwrap();
        }
        let conflicts = registry.conflicts();
        type Prefix<'a> = (Option<&'a str>, &'a [(String, String)]);
        let mut prefixes: Vec<Prefix<'_>> = conflicts
            .iter()
            .filter(|conflict| conflict.prefix && conflict.keys == "g")
            .map(|conflict| (conflict.context.as_deref(), conflict.shadowed.as_slice()))
            .collect();
        prefixes.sort_by_key(|(context, _)| *context);
        assert_eq!(
            prefixes,
            vec![
                (
                    Some("!Editor"),
                    &[("d".to_owned(), "page-gu".to_owned())][..]
                ),
                (
                    Some("Editor"),
                    &[("b".to_owned(), "editor-gt".to_owned())][..]
                ),
            ]
        );
        let exact: Vec<&KeyConflict> = conflicts
            .iter()
            .filter(|conflict| !conflict.prefix)
            .collect();
        assert_eq!(exact.len(), 1, "{conflicts:?}");
        assert_eq!(exact[0].context.as_deref(), Some("Editor"));
        assert_eq!(When::parse("b && !a && b").unwrap().canonical(), "!a && b");
    }

    fn scoped(owner: &str, command: &str, keys: &str, when: Option<&str>) -> PluginBinding {
        let binding = PluginBinding::new(owner, command, keys).unwrap();
        match when {
            Some(when) => binding.when(when).unwrap(),
            None => binding.layer(KeyLayer::User),
        }
    }

    type Found<'a> = (
        bool,
        Option<&'a str>,
        &'a (String, String),
        &'a [(String, String)],
    );

    fn summary<'a>(conflicts: &'a [KeyConflict], keys: &str) -> Vec<Found<'a>> {
        let mut found: Vec<Found<'a>> = conflicts
            .iter()
            .filter(|conflict| conflict.keys == keys)
            .map(|conflict| {
                (
                    conflict.prefix,
                    conflict.context.as_deref(),
                    &conflict.winner,
                    conflict.shadowed.as_slice(),
                )
            })
            .collect();
        found.sort_by_key(|(prefix, context, _, _)| (*prefix, *context));
        found
    }

    #[test]
    fn a_higher_global_prefix_reports_each_context_it_shadows() {
        let global = ("user".to_owned(), "go".to_owned());
        let tab = [("b".to_owned(), "editor-gt".to_owned())];
        let page = [("c".to_owned(), "page-gu".to_owned())];
        let bindings = [
            scoped("b", "editor-gt", "g t", Some("Editor")),
            scoped("c", "page-gu", "g u", Some("!Editor")),
            scoped("user", "go", "g", None),
        ];
        for order in [[0, 1, 2], [2, 0, 1], [1, 2, 0]] {
            let mut registry = PluginKeymapRegistry::new();
            for at in order {
                let _ = registry.register(bindings[at].clone()).unwrap();
            }
            let conflicts = registry.conflicts();
            assert_eq!(
                summary(&conflicts, "g"),
                vec![
                    (true, Some("!Editor"), &global, &page[..]),
                    (true, Some("Editor"), &global, &tab[..]),
                ],
                "{order:?}: {conflicts:?}"
            );
        }
    }

    #[test]
    fn a_higher_global_binding_reports_each_context_it_shadows_exactly() {
        let global = ("user".to_owned(), "global-x".to_owned());
        let editor = [("b".to_owned(), "editor-x".to_owned())];
        let page = [("c".to_owned(), "page-x".to_owned())];
        let bindings = [
            scoped("b", "editor-x", "x", Some("Editor")),
            scoped("c", "page-x", "x", Some("!Editor")),
            scoped("user", "global-x", "x", None),
        ];
        for order in [[0, 1, 2], [2, 0, 1], [1, 2, 0]] {
            let mut registry = PluginKeymapRegistry::new();
            for at in order {
                let _ = registry.register(bindings[at].clone()).unwrap();
            }
            let conflicts = registry.conflicts();
            assert_eq!(
                summary(&conflicts, "x"),
                vec![
                    (false, Some("!Editor"), &global, &page[..]),
                    (false, Some("Editor"), &global, &editor[..]),
                ],
                "{order:?}: {conflicts:?}"
            );
        }
    }

    #[test]
    fn scoped_higher_priority_overrides_both_report_over_a_global_binding() {
        let mut registry = PluginKeymapRegistry::new();
        let _ = registry
            .register(
                PluginBinding::new("base", "global-x", "x")
                    .unwrap()
                    .priority(0),
            )
            .unwrap();
        let _ = registry
            .register(
                PluginBinding::new("ed", "editor-x", "x")
                    .unwrap()
                    .when("Editor")
                    .unwrap()
                    .priority(2),
            )
            .unwrap();
        let _ = registry
            .register(
                PluginBinding::new("pg", "page-x", "x")
                    .unwrap()
                    .when("!Editor")
                    .unwrap()
                    .priority(1),
            )
            .unwrap();
        let conflicts = registry.conflicts();
        let global = [("base".to_owned(), "global-x".to_owned())];
        let ed = ("ed".to_owned(), "editor-x".to_owned());
        let pg = ("pg".to_owned(), "page-x".to_owned());
        assert_eq!(
            summary(&conflicts, "x"),
            vec![
                (false, Some("!Editor"), &pg, &global[..]),
                (false, Some("Editor"), &ed, &global[..]),
            ],
            "{conflicts:?}"
        );
    }

    #[test]
    fn completely_covered_global_binding_is_not_reported_as_prefix_winner() {
        let mut registry = PluginKeymapRegistry::new();
        let _ = registry
            .register(PluginBinding::new("base", "global-g", "g").unwrap())
            .unwrap();
        let _ = registry
            .register(
                PluginBinding::new("ed", "editor-g", "g")
                    .unwrap()
                    .when("Editor")
                    .unwrap()
                    .layer(KeyLayer::User),
            )
            .unwrap();
        let _ = registry
            .register(
                PluginBinding::new("pg", "page-g", "g")
                    .unwrap()
                    .when("!Editor")
                    .unwrap()
                    .layer(KeyLayer::User),
            )
            .unwrap();
        let _ = registry
            .register(PluginBinding::new("chord", "goto-tab", "g t").unwrap())
            .unwrap();
        let conflicts = registry.conflicts();
        let prefix_winners: Vec<(&str, &str)> = conflicts
            .iter()
            .filter(|conflict| conflict.prefix && conflict.keys == "g")
            .map(|conflict| (conflict.winner.0.as_str(), conflict.winner.1.as_str()))
            .collect();
        assert!(
            !prefix_winners.contains(&("base", "global-g")),
            "covered global binding must not appear as prefix winner: {conflicts:?}"
        );
        assert!(prefix_winners.contains(&("ed", "editor-g")));
        assert!(prefix_winners.contains(&("pg", "page-g")));
    }

    #[test]
    fn deep_partition_of_seventeen_flags_still_fully_covers_a_global_binding() {
        let mut registry = PluginKeymapRegistry::new();
        let _ = registry
            .register(PluginBinding::new("base", "global-g", "g").unwrap())
            .unwrap();
        let _ = registry
            .register(PluginBinding::new("chord", "goto-tab", "g t").unwrap())
            .unwrap();
        let flags: Vec<String> = (0..17).map(|i| format!("Flag{i}")).collect();
        for i in 0..flags.len() {
            let mut clauses: Vec<String> = flags[..i].iter().map(|f| format!("!{f}")).collect();
            clauses.push(flags[i].clone());
            let expr = clauses.join(" && ");
            let _ = registry
                .register(
                    PluginBinding::new("cover", format!("branch-{i}"), "g")
                        .unwrap()
                        .when(&expr)
                        .unwrap()
                        .layer(KeyLayer::User),
                )
                .unwrap();
        }
        let partial = registry.conflicts();
        assert!(
            partial
                .iter()
                .any(|c| c.prefix && c.keys == "g" && c.winner.1 == "global-g"),
            "with all-false uncovered, global-g is still a prefix winner: {partial:?}"
        );
        let all_false = flags
            .iter()
            .map(|f| format!("!{f}"))
            .collect::<Vec<_>>()
            .join(" && ");
        let _ = registry
            .register(
                PluginBinding::new("cover", "branch-none", "g")
                    .unwrap()
                    .when(&all_false)
                    .unwrap()
                    .layer(KeyLayer::User),
            )
            .unwrap();
        let full = registry.conflicts();
        assert!(
            !full
                .iter()
                .any(|c| c.prefix && c.keys == "g" && c.winner.1 == "global-g"),
            "with all 18 partition branches present, global-g is completely covered: {full:?}"
        );
    }

    #[test]
    fn oversized_when_and_binding_strings_are_rejected() {
        let too_many_terms = (0..=MAX_WHEN_TERMS)
            .map(|i| format!("F{i}"))
            .collect::<Vec<_>>()
            .join(" && ");
        assert!(matches!(
            When::parse(&too_many_terms),
            Err(KeymapError::Invalid(_))
        ));
        let too_long_when = "a".repeat(MAX_WHEN_LEN + 1);
        assert!(matches!(
            When::parse(&too_long_when),
            Err(KeymapError::Invalid(_))
        ));
        let too_long_id = "x".repeat(MAX_BINDING_ID_LEN + 1);
        assert!(matches!(
            PluginBinding::new(&too_long_id, "cmd", "x"),
            Err(KeymapError::Invalid(_))
        ));
        assert!(matches!(
            PluginBinding::new("owner", &too_long_id, "x"),
            Err(KeymapError::Invalid(_))
        ));
        let too_long_keys = "a ".repeat(MAX_KEYS_LEN);
        assert!(matches!(
            PluginBinding::new("owner", "cmd", &too_long_keys),
            Err(KeymapError::Invalid(_))
        ));
        let malformed_stroke = "badmod+".repeat(30);
        let Err(KeymapError::Invalid(clipped)) = parse_sequence(&malformed_stroke) else {
            panic!("expected invalid stroke error");
        };
        assert!(
            clipped.len() <= 128,
            "invalid stroke error payload must be clipped to 128 bytes, got {}",
            clipped.len()
        );
        let mut registry = PluginKeymapRegistry::new();
        for index in 0..MAX_BINDINGS_PER_KEY {
            let _ = registry
                .register(
                    PluginBinding::new("p", format!("c{index}"), "k")
                        .unwrap()
                        .when(&format!("F{index}"))
                        .unwrap(),
                )
                .unwrap();
        }
        assert_eq!(
            registry.register(PluginBinding::new("p", "overflow", "k").unwrap()),
            Err(KeymapError::Full)
        );
    }

    #[test]
    fn aborted_chord_runs_pending_exact_prefix_before_new_key() {
        let mut registry = PluginKeymapRegistry::new();
        let _ = registry
            .register(PluginBinding::new("p", "go", "g").unwrap())
            .unwrap();
        let _ = registry
            .register(PluginBinding::new("p", "goto-tab", "g t").unwrap())
            .unwrap();
        let _ = registry
            .register(PluginBinding::new("p", "extra", "x").unwrap())
            .unwrap();
        let now = Instant::now();
        assert_eq!(
            press(&mut registry, "g", &[], now),
            vec![KeyOutcome::Pending]
        );
        assert_eq!(
            press(&mut registry, "x", &[], now + Duration::from_millis(10)),
            vec![
                KeyOutcome::Run {
                    owner: "p".into(),
                    command: "go".into(),
                },
                KeyOutcome::Run {
                    owner: "p".into(),
                    command: "extra".into(),
                },
            ]
        );
    }

    #[test]
    fn conflicts_are_indexed_and_capped_on_dense_registrations() {
        let mut registry = PluginKeymapRegistry::new();
        for key_idx in 0..40 {
            let key = format!("a b {}", (b'a' + (key_idx % 26)) as char);
            let chord = if key_idx < 26 {
                key
            } else {
                format!("c d {}", (b'a' + (key_idx - 26)) as char)
            };
            for slot in 0..20 {
                let _ = registry
                    .register(
                        PluginBinding::new(format!("p{slot}"), format!("c{slot}"), &chord)
                            .unwrap()
                            .when(&format!("F{slot}"))
                            .unwrap(),
                    )
                    .unwrap();
            }
        }
        let conflicts = registry.conflicts();
        assert!(!conflicts.is_empty());
        assert!(conflicts.len() <= MAX_REPORTED_CONFLICTS);
    }

    #[test]
    fn conflicts_charge_setup_against_sat_budget_on_max_bindings() {
        let mut registry = PluginKeymapRegistry::new();
        let long_when: String = (0..16)
            .map(|i| format!("v{i}"))
            .collect::<Vec<_>>()
            .join(" && ");
        for key_idx in 0..64 {
            let first = (b'a' + (key_idx / 26) as u8) as char;
            let second = (b'a' + (key_idx % 26) as u8) as char;
            let chord = format!("g {first} {second}");
            for slot in 0..MAX_BINDINGS_PER_KEY {
                let expr = format!("{long_when} && s{slot}");
                let _ = registry
                    .register(
                        PluginBinding::new(format!("p{slot}"), format!("c{slot}"), &chord)
                            .unwrap()
                            .when(&expr)
                            .unwrap(),
                    )
                    .unwrap();
            }
        }
        let started = Instant::now();
        let conflicts = registry.conflicts();
        assert!(conflicts.len() <= MAX_REPORTED_CONFLICTS);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "conflicts() took {:?} on maxed-out scoped bindings",
            started.elapsed()
        );
    }

    #[test]
    fn a_pending_chord_belongs_to_the_window_that_started_it() {
        let normal = gpui::WindowId::from(1u64);
        let private = gpui::WindowId::from(2u64);
        assert!(timer_may_fire(Some(normal), Some(normal), Some(normal)));
        assert!(!timer_may_fire(Some(normal), Some(normal), Some(private)));
        assert!(!timer_may_fire(Some(normal), Some(normal), None));
        assert!(!timer_may_fire(Some(private), Some(normal), Some(normal)));
        assert!(!timer_may_fire(None, Some(normal), Some(normal)));
        assert!(timer_may_fire(None, None, None));

        let mut registry = PluginKeymapRegistry::new();
        let _ = registry
            .register(PluginBinding::new("plugin:keys", "k.chord", "ctrl-k ctrl-j").unwrap())
            .unwrap();
        let now = Instant::now();
        assert_eq!(
            press(&mut registry, "ctrl-k", LIVE_CONTEXTS, now),
            vec![KeyOutcome::Pending]
        );
        registry.pending_window = Some(normal);
        assert_eq!(registry.pending_window(), Some(normal));
        assert!(!registry.left_pending_window(normal, true));
        assert!(registry.left_pending_window(private, true));
        assert!(registry.left_pending_window(normal, false));
        assert!(!registry.left_pending_window(private, false));
        assert_eq!(
            registry.tick(now + CHORD_TIMEOUT),
            Some(KeyOutcome::Unmatched)
        );
        assert_eq!(registry.pending_window(), None);
    }

    #[gpui::test]
    fn a_chord_left_pending_never_fires_after_another_window_takes_focus(
        cx: &mut gpui::TestAppContext,
    ) {
        let fired = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = std::rc::Rc::clone(&fired);
        let normal = gpui::WindowId::from(1u64);
        let private = gpui::WindowId::from(2u64);
        cx.update(|cx| {
            let mut registry = PluginKeymapRegistry::new();
            let _ = registry
                .register(PluginBinding::new("plugin:keys", "k.go", "ctrl-k").unwrap())
                .unwrap();
            let _ = registry
                .register(PluginBinding::new("plugin:keys", "k.chord", "ctrl-k ctrl-j").unwrap())
                .unwrap();
            cx.set_global(registry);
            set_command_sink(
                Some(std::rc::Rc::new(move |_: &str, _: &str, _: &mut App| {
                    seen.set(seen.get() + 1)
                })),
                cx,
            );
            assert!(dispatch_live_in(
                Some(normal),
                Stroke::parse("ctrl-k").unwrap(),
                Instant::now(),
                false,
                cx,
            ));
            assert_eq!(
                cx.global::<PluginKeymapRegistry>().pending_window(),
                Some(normal)
            );
            note_window_activation(private, true, cx);
            assert!(cx.global::<PluginKeymapRegistry>().pending().is_empty());
            assert_eq!(cx.global::<PluginKeymapRegistry>().pending_window(), None);
        });
        cx.executor().advance_clock(CHORD_TIMEOUT * 2);
        cx.run_until_parked();
        assert_eq!(fired.get(), 0, "the chord was dropped when focus moved");

        cx.update(|cx| {
            assert!(dispatch_live_in(
                Some(normal),
                Stroke::parse("ctrl-k").unwrap(),
                Instant::now(),
                false,
                cx,
            ));
        });
        cx.executor().advance_clock(CHORD_TIMEOUT * 2);
        cx.run_until_parked();
        assert_eq!(
            fired.get(),
            0,
            "a timer whose window isn't the active one cancels instead of firing"
        );
        cx.update(|cx| {
            assert!(cx.global::<PluginKeymapRegistry>().pending().is_empty());
        });
    }
}
