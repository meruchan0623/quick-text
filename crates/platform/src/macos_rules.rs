//! The macOS backend's decisions that need no Apple API: how a key code edits
//! the typed-key buffer, which conditions pause detection for now, which
//! event a replayed mouse move becomes, how a Windows wheel delta scrolls,
//! what a clipboard backup keeps, which focus the monitor keeps while an
//! app is too busy to answer, and the history verdict of a run. They are
//! compiled into the tests of every platform, so they are checked on the
//! Windows CI too; `macos.rs` only applies them.
use crate::health::{Outcome, ReasonCode};
use crate::traits::RestorePolicy;
use quicker_domain::{ActionPlan, KeyClass, Operation, OutputMethod, WheelAxis, WheelUnit};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Class of a macOS virtual key code (Carbon `kVK_*`) for the shared buffer
/// rules ([`quicker_domain::key_edit`]), matching the Windows table.
pub(crate) fn key_class(code: u16) -> KeyClass {
    match code {
        // Cmd (54, 55), Shift (56, 60), Caps Lock (57), Option (58, 61),
        // Control (59, 62), Fn (63).
        54..=63 => KeyClass::Modifier,
        51 => KeyClass::Backspace,
        // Return, keypad Enter, Tab, Esc, forward Delete, Home, Page Up,
        // End, Page Down, arrows.
        36 | 76 | 48 | 53 | 117 | 115 | 116 | 119 | 121 | 123..=126 => KeyClass::Navigation,
        _ => KeyClass::Other,
    }
}

/// Why the platform blocks detection right now, if it does
/// (`PauseReasons::PLATFORM`). These conditions come and go on their own:
/// the backend sets the reason while one holds and clears it after, so they
/// neither become a manual pause nor count against the input health.
pub(crate) fn platform_block(secure_input: bool, tap_restarting: bool) -> Option<&'static str> {
    if tap_restarting {
        Some("macOS disabled the event tap; it is being reinstalled")
    } else if secure_input {
        Some("Secure Input is active; native input is paused until it ends")
    } else {
        None
    }
}

/// The Quartz event type and button number a replayed mouse move is posted
/// as. With a task-held button it is that button's drag (left 6, right 7,
/// other 27), so a recorded drag selects or moves in the target; otherwise a
/// plain move (5). The left button wins over the right, both over others.
pub(crate) fn move_event(held: &BTreeSet<u32>) -> (u32, u32) {
    match held.iter().next() {
        None => (5, 0),
        Some(0) => (6, 0),
        Some(1) => (7, 1),
        Some(&other) => (27, other),
    }
}

/// One wheel notch in Windows `WHEEL_DELTA` units.
const WHEEL_DELTA: i32 = 120;

/// Turns the 1/120-notch deltas of a Windows recording into the line
/// steps macOS scrolls by. A precision touchpad sends many small deltas; the
/// remainder carries over to the next step on the same axis, so a run of
/// them still scrolls as far as the recording did, instead of each rounding
/// to nothing.
#[derive(Debug, Default)]
pub(crate) struct WheelSteps {
    vertical: i32,
    horizontal: i32,
}

impl WheelSteps {
    /// Lines to post for one wheel step (0: nothing to post yet).
    pub(crate) fn lines(&mut self, axis: WheelAxis, amount: i32, unit: WheelUnit) -> i32 {
        if unit == WheelUnit::Clicks {
            return amount;
        }
        let residue = match axis {
            WheelAxis::Vertical => &mut self.vertical,
            WheelAxis::Horizontal => &mut self.horizontal,
        };
        let total = residue.saturating_add(amount);
        // Truncates toward zero, so the sign of what is left stays the sign
        // of the scroll and opposite deltas cancel.
        let lines = total / WHEEL_DELTA;
        *residue = total % WHEEL_DELTA;
        lines
    }
}

/// Waits up to `wait` for `held` to turn false (a key or modifier the user
/// is still pressing), checking every 10 ms. Whether it came up in time.
pub(crate) fn released_within(wait: Duration, mut held: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + wait;
    while held() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Whether a Quartz event was synthesized by this process and must be ignored
/// to prevent feedback loops. Events carrying our own `MARK` in
/// `kCGEventSourceUserData` (field 42) or originating from our own PID in
/// `kCGEventSourceUnixProcessID` (field 41) are ignored; events from other
/// processes (such as remote desktop servers, key remappers, or IME helpers)
/// are allowed through.
pub(crate) const fn is_own_injected_event(
    user_data: i64,
    mark: i64,
    source_pid: i64,
    self_pid: i64,
) -> bool {
    user_data == mark || (source_pid > 0 && source_pid == self_pid)
}

/// Accessibility metadata read from `AXFocusedUIElement`, when the frontmost
/// application exposes one. Used only for negative veto checks (e.g.
/// `AXSecureTextField`); never mixed into the focus identity so transient
/// element churn from IME candidate windows does not clear the buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AxElementInfo<'a> {
    pub(crate) role: Option<&'a str>,
    pub(crate) subrole: Option<&'a str>,
}

/// Outcome of resolving a macOS foreground focus identity from `NSWorkspace`
/// plus optional Accessibility attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedFocus {
    /// Non-zero stable focus identity when expansion is allowed; `0` when
    /// blocked (self process, missing Accessibility trust, or secure field).
    pub(crate) id: u64,
    /// True when full window+element Accessibility metadata was unavailable
    /// (e.g. Chromium/Electron returning `kAXErrorNoValue` or timing out) and
    /// `id` fell back to a coarser `pid`/`window` identity.
    pub(crate) degraded: bool,
    /// True when the focused control is explicitly a password/secure field.
    pub(crate) blocked_secure: bool,
}

/// Resolves a macOS foreground focus identity using a veto model (matching
/// Windows): block self, untrusted Accessibility, and explicit secure text
/// fields (`AXSecureTextField`), while degrading gracefully to window/process
/// identity when Chromium/Electron/terminal apps do not expose an
/// `AXTextArea`/`AXTextField` element.
pub(crate) fn resolve_foreground_id(
    pid: i32,
    self_pid: i32,
    trusted: bool,
    window_hash: Option<u64>,
    element: Option<AxElementInfo<'_>>,
) -> ResolvedFocus {
    if pid <= 0 || pid == self_pid || !trusted {
        return ResolvedFocus {
            id: 0,
            degraded: false,
            blocked_secure: false,
        };
    }
    if let Some(elem) = element {
        if elem.subrole == Some("AXSecureTextField") || elem.role == Some("AXSecureTextField") {
            return ResolvedFocus {
                id: 0,
                degraded: false,
                blocked_secure: true,
            };
        }
    }
    let pid_mix = (pid as u64).wrapping_mul(0x9e3779b97f4a7c15);
    let (raw_id, degraded) = match (window_hash, element) {
        (Some(win), Some(_)) => (pid_mix ^ win.rotate_left(19), false),
        (Some(win), None) => (pid_mix ^ win.rotate_left(19), true),
        (None, Some(_)) | (None, None) => (pid_mix ^ 0xbf58476d1ce4e5b9, true),
    };
    ResolvedFocus {
        id: if raw_id == 0 { 1 } else { raw_id },
        degraded,
        blocked_secure: false,
    }
}

/// Consecutive Accessibility timeouts the monitor rides out with the last
/// known focus (about half a second of polling).
const FOCUS_TIMEOUT_GRACE: u32 = 10;

/// The focus the monitor publishes. An app busy with the keys just typed can
/// miss the Accessibility timeout; read as "no control" or a coarser fallback,
/// that would clear the buffer mid-word and stop pending work. While the same
/// app stays in front (and is not a secure field), a timed-out read keeps the
/// last known control, for at most [`FOCUS_TIMEOUT_GRACE`] reads in a row.
/// The checks before sending input read the focus again (`verified_foreground`).
#[derive(Debug, Default)]
pub(crate) struct FocusTracker {
    last: Option<crate::Foreground>,
    misses: u32,
}

impl FocusTracker {
    /// The focus to publish for one read: `probed`, unless it timed out.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(crate) fn observe(
        &mut self,
        probed: crate::Foreground,
        timed_out: bool,
    ) -> crate::Foreground {
        self.observe_resolved(probed, timed_out, false, false)
    }

    /// [`observe`] with explicit degraded/secure metadata from
    /// [`resolve_foreground_id`]: a secure field always takes effect at once
    /// (never rides out with the previous focus), while a timed-out degraded
    /// read for the same app keeps the last known fine-grained focus for up to
    /// [`FOCUS_TIMEOUT_GRACE`] ticks.
    pub(crate) fn observe_resolved(
        &mut self,
        probed: crate::Foreground,
        timed_out: bool,
        degraded: bool,
        blocked_secure: bool,
    ) -> crate::Foreground {
        if blocked_secure {
            self.misses = 0;
            self.last = Some(probed.clone());
            return probed;
        }
        if let Some(last) = &self.last {
            if timed_out
                && (probed.id == 0 || degraded)
                && last.id != 0
                && last.process == probed.process
                && self.misses < FOCUS_TIMEOUT_GRACE
            {
                self.misses += 1;
                return last.clone();
            }
        }
        self.misses = 0;
        self.last = Some(probed.clone());
        probed
    }
}

/// Whether the plan's first clipboard step (`first`) may be written before
/// the trigger is erased, as on Windows (`written_before_erase`): only when
/// every step before it just types text. After a key, chord or click the
/// target may copy or cut, so the write waits for its own step.
pub(crate) fn written_before_erase(plan: &ActionPlan, first: usize) -> bool {
    plan.steps[..first.min(plan.steps.len())]
        .iter()
        .all(|step| {
            matches!(
                step.operation,
                Operation::Text {
                    method: OutputMethod::Keys,
                    ..
                }
            )
        })
}

/// UTIs whose data is text, the only ones `TextOnly` backs up.
const TEXT_TYPES: &[&str] = &[
    "public.utf8-plain-text",
    "public.utf16-plain-text",
    "public.utf16-external-plain-text",
    "public.plain-text",
    "NSStringPboardType",
];

/// What a clipboard backup does with one pasteboard type (B-08).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backup {
    /// Back up its bytes and restore them.
    Copy,
    /// Not restorable (a promised or private type whose data only its owner
    /// can provide): left out and counted as skipped.
    Skip,
    /// Left out without being counted (TextOnly's non-text types).
    Ignore,
    /// Refuse the action before the trigger is erased.
    Refuse,
}

/// The backup decision for a type: `readable` is whether NSPasteboard gave
/// its data. Under `Full` every unreadable type refuses, as before.
pub(crate) fn backup(policy: RestorePolicy, kind: &str, readable: bool) -> Backup {
    if policy == RestorePolicy::TextOnly && !TEXT_TYPES.contains(&kind) {
        return Backup::Ignore;
    }
    match (readable, policy) {
        (true, _) => Backup::Copy,
        (false, RestorePolicy::Full) => Backup::Refuse,
        (false, _) => Backup::Skip,
    }
}

/// Whether a finished backup must still refuse: `BestEffort` never restores
/// an empty clipboard over one that held data (Windows does the same);
/// `TextOnly` opted into dropping everything that is not text.
pub(crate) fn backup_refused(policy: RestorePolicy, had_types: bool, kept_types: bool) -> bool {
    policy == RestorePolicy::BestEffort && had_types && !kept_types
}

/// Reason codes recognised in the macOS run messages; the first matching
/// fragment wins. Every fragment is a text `macos.rs` produces (`guarded`,
/// `native_ready`, the clipboard lease and the action steps).
const REASONS: &[(&str, ReasonCode)] = &[
    ("Cancelled", ReasonCode::Cancelled),
    ("Execution timeout", ReasonCode::ExecutorTimeout),
    ("Secure Input", ReasonCode::ProtectedControl),
    ("Grant ", ReasonCode::EngineDown),
    ("macOS denied synthetic input", ReasonCode::EngineDown),
    ("event tap", ReasonCode::EngineDown),
    ("Physical input or focus changed", ReasonCode::StaleInput),
    ("revision changed", ReasonCode::StaleInput),
    ("Revision changed", ReasonCode::StaleInput),
    (
        "Focused application/window/control changed",
        ReasonCode::FocusChanged,
    ),
    ("not the current foreground", ReasonCode::FocusChanged),
    ("modifier is held", ReasonCode::ModifierHeld),
    ("physically held", ReasonCode::ModifierHeld),
    ("already held", ReasonCode::ModifierHeld),
    ("Physical mouse button", ReasonCode::ModifierHeld),
    ("Physical key conflicts", ReasonCode::ModifierHeld),
    ("exceeds 64 MB", ReasonCode::ClipboardTooLarge),
    ("too many objects", ReasonCode::ClipboardTooLarge),
    ("could not be preserved", ReasonCode::ClipboardFormatSkipped),
    (
        "No clipboard format could be preserved",
        ReasonCode::ClipboardFormatSkipped,
    ),
    ("Clipboard changed", ReasonCode::ClipboardChanged),
    ("Clipboard ownership", ReasonCode::ClipboardChanged),
    ("Clipboard data is unreadable", ReasonCode::ClipboardBusy),
    ("NSPasteboard rejected", ReasonCode::ClipboardBusy),
];

/// Reason of a run that stopped with `message`. Unrecognised texts are
/// `Internal`, which counts as an engine failure.
pub(crate) fn reason_for(message: &str) -> ReasonCode {
    REASONS
        .iter()
        .find(|(fragment, _)| message.contains(fragment))
        .map_or(ReasonCode::Internal, |(_, reason)| *reason)
}

/// Where the worker stopped a run that did not get to execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Expanding the rule's action failed.
    Resolve,
    /// The plan was refused before anything was sent.
    Preflight,
    /// `execute` returned an error (nothing typed; the lease restored the
    /// clipboard).
    Execute,
}

/// History verdict of one automatic run: outcome, reason, completed steps
/// and side effects. A finished result keeps its own counts; an error had
/// no side effects. The outcome follows the Windows rule
/// ([`crate::history::outcome_for`]).
pub(crate) fn verdict(
    result: &Result<crate::ExecutionResult, (Stop, String)>,
) -> (Outcome, ReasonCode, usize, bool) {
    match result {
        Ok(run) => {
            let reason = match run.status.as_str() {
                "cancelled" => Some(ReasonCode::Cancelled),
                "failed" => Some(reason_for(&run.message)),
                _ => None,
            };
            let (outcome, reason) = reason.map_or((Outcome::Succeeded, ReasonCode::Ok), |reason| {
                (
                    crate::history::outcome_for(reason, run.side_effects),
                    reason,
                )
            });
            (outcome, reason, run.completed_steps, run.side_effects)
        }
        Err((stop, message)) => {
            let reason = match stop {
                Stop::Resolve => ReasonCode::ResolveFailed,
                Stop::Preflight => ReasonCode::PreflightFailed,
                Stop::Execute => reason_for(message),
            };
            (crate::history::outcome_for(reason, false), reason, 0, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ExecutionResult;
    use quicker_domain::{key_edit, KeyEdit, SourceSpan, Step};

    #[test]
    fn mac_key_codes_edit_the_buffer_like_windows() {
        let edit =
            |code, text: &str, modified| key_edit(key_class(code), Some(text.into()), modified);
        // Shift, Caps Lock and the other modifiers keep the buffer.
        for code in 54..=63 {
            assert_eq!(edit(code, "", false), KeyEdit::Neutral, "{code}");
        }
        assert_eq!(edit(51, "\u{8}", false), KeyEdit::Backspace);
        assert_eq!(edit(51, "\u{8}", true), KeyEdit::Reset);
        // Return, Tab and the caret keys reset; they are not terminators.
        for code in [36, 76, 48, 53, 117, 115, 116, 119, 121, 123, 124, 125, 126] {
            assert_eq!(edit(code, "\r", false), KeyEdit::Reset, "{code}");
        }
        // Any character the layout types counts, not only ASCII.
        assert_eq!(edit(14, "é", false), KeyEdit::Text("é".into()));
        assert_eq!(edit(49, " ", false), KeyEdit::Text(" ".into()));
        assert_eq!(edit(8, "c", true), KeyEdit::Reset);
    }

    #[test]
    fn transient_conditions_name_their_block() {
        assert_eq!(platform_block(false, false), None);
        assert!(platform_block(true, false)
            .unwrap()
            .contains("Secure Input"));
        assert!(platform_block(true, true).unwrap().contains("event tap"));
    }

    #[test]
    fn a_held_key_is_waited_for_up_to_the_limit() {
        let mut polls = 0;
        assert!(released_within(Duration::from_millis(200), || {
            polls += 1;
            polls < 3
        }));
        assert_eq!(polls, 3);
        assert!(released_within(Duration::ZERO, || false));
        assert!(!released_within(Duration::from_millis(30), || true));
    }

    #[test]
    fn a_busy_app_keeps_its_focus_for_a_while() {
        let focus = |process: &str, id| crate::Foreground {
            platform: "macos".into(),
            bundle_id: process.into(),
            id,
            process: process.into(),
            title: String::new(),
        };
        let mut tracker = FocusTracker::default();
        assert_eq!(tracker.observe(focus("com.a", 7), false).id, 7);
        // A timed-out read of the same app keeps the control...
        for _ in 0..FOCUS_TIMEOUT_GRACE {
            assert_eq!(tracker.observe(focus("com.a", 0), true).id, 7);
        }
        // ...for a limited number of reads in a row.
        assert_eq!(tracker.observe(focus("com.a", 0), true).id, 0);
        assert_eq!(tracker.observe(focus("com.a", 7), false).id, 7);
        // An answer, another app or a non-editable control is taken as is.
        assert_eq!(tracker.observe(focus("com.a", 0), false).id, 0);
        assert_eq!(tracker.observe(focus("com.a", 7), false).id, 7);
        assert_eq!(tracker.observe(focus("com.b", 0), true).id, 0);
        assert_eq!(tracker.observe(focus("com.a", 7), false).id, 7);
        assert_eq!(tracker.observe(focus("com.a", 9), true).id, 9);
        // A good read resets the count.
        tracker.observe(focus("com.a", 0), true);
        tracker.observe(focus("com.a", 9), false);
        for _ in 0..FOCUS_TIMEOUT_GRACE {
            assert_eq!(tracker.observe(focus("com.a", 0), true).id, 9);
        }
        // A timed-out degraded read keeps the fine-grained focus, while a
        // secure field always blocks immediately.
        tracker.observe_resolved(focus("com.a", 42), false, false, false);
        assert_eq!(
            tracker
                .observe_resolved(focus("com.a", 99), true, true, false)
                .id,
            42
        );
        assert_eq!(
            tracker
                .observe_resolved(focus("com.a", 0), true, false, true)
                .id,
            0
        );
    }

    #[test]
    fn own_injected_events_are_ignored_while_external_tools_pass_through() {
        const MARK: i64 = 0x51545854;
        let self_pid = 26806;
        // Hardware keyboard event: user_data=0, source_pid=0 -> allowed.
        assert!(!is_own_injected_event(0, MARK, 0, self_pid));
        // Remote desktop (e.g. UURemoteServer PID 811) / remapper -> allowed.
        assert!(!is_own_injected_event(0, MARK, 811, self_pid));
        // Our own event tagged with MARK -> ignored.
        assert!(is_own_injected_event(MARK, MARK, 0, self_pid));
        assert!(is_own_injected_event(MARK, MARK, self_pid, self_pid));
        // Our own event even without MARK -> ignored by self_pid.
        assert!(is_own_injected_event(0, MARK, self_pid, self_pid));
    }

    #[test]
    fn foreground_id_vetoes_self_untrusted_and_secure_while_degrading_for_chromium_and_electron() {
        let self_pid = 1000;
        // Self process and untrusted Accessibility are always blocked.
        assert_eq!(
            resolve_foreground_id(self_pid, self_pid, true, Some(10), None),
            ResolvedFocus {
                id: 0,
                degraded: false,
                blocked_secure: false,
            }
        );
        assert_eq!(
            resolve_foreground_id(2000, self_pid, false, Some(10), None),
            ResolvedFocus {
                id: 0,
                degraded: false,
                blocked_secure: false,
            }
        );
        // Explicit secure text fields (password inputs) are vetoed.
        for (role, subrole) in [
            (Some("AXTextField"), Some("AXSecureTextField")),
            (Some("AXSecureTextField"), None),
        ] {
            let blocked = resolve_foreground_id(
                2000,
                self_pid,
                true,
                Some(10),
                Some(AxElementInfo { role, subrole }),
            );
            assert_eq!(blocked.id, 0);
            assert!(blocked.blocked_secure);
        }
        // Native Cocoa AXTextArea / AXTextField produces full non-degraded id.
        let native = resolve_foreground_id(
            2000,
            self_pid,
            true,
            Some(10),
            Some(AxElementInfo {
                role: Some("AXTextArea"),
                subrole: None,
            }),
        );
        assert_ne!(native.id, 0);
        assert!(!native.degraded);
        assert!(!native.blocked_secure);
        // Non-TextField AX roles (AXGroup / AXWebArea / AXComboBox) are allowed.
        for role in ["AXGroup", "AXWebArea", "AXComboBox", "AXSearchField"] {
            let non_text = resolve_foreground_id(
                2000,
                self_pid,
                true,
                Some(10),
                Some(AxElementInfo {
                    role: Some(role),
                    subrole: None,
                }),
            );
            assert_ne!(non_text.id, 0, "{role}");
            assert!(!non_text.degraded, "{role}");
            assert!(!non_text.blocked_secure, "{role}");
        }
        // Chromium/Electron with window but missing AXFocusedUIElement (-25212) degrades cleanly.
        let edge = resolve_foreground_id(1552, self_pid, true, Some(0xabc), None);
        assert_ne!(edge.id, 0);
        assert!(edge.degraded);
        assert!(!edge.blocked_secure);
        // Missing both window and element (e.g. initial timeout) still degrades to a stable pid id.
        let busy = resolve_foreground_id(47661, self_pid, true, None, None);
        assert_ne!(busy.id, 0);
        assert!(busy.degraded);
        assert!(!busy.blocked_secure);
        // Different windows of the same app produce distinct focus ids.
        let edge_other = resolve_foreground_id(1552, self_pid, true, Some(0xdef), None);
        assert_ne!(edge.id, edge_other.id);
    }

    #[test]
    fn window_focus_id_is_stable_across_element_churn_but_changes_on_window_app_or_secure() {
        let self_pid = 1000;
        let elem_a = Some(AxElementInfo {
            role: Some("AXTextArea"),
            subrole: None,
        });
        let elem_b = Some(AxElementInfo {
            role: Some("AXWebArea"),
            subrole: None,
        });
        let base = resolve_foreground_id(2000, self_pid, true, Some(0x10), elem_a);
        let switched_elem = resolve_foreground_id(2000, self_pid, true, Some(0x10), elem_b);
        let missing_elem = resolve_foreground_id(2000, self_pid, true, Some(0x10), None);
        assert_ne!(base.id, 0);
        assert_eq!(base.id, switched_elem.id);
        assert_eq!(base.id, missing_elem.id);

        // Without a window hash, element churn also keeps the same pid-level fallback id.
        let pid_only_with_elem = resolve_foreground_id(2000, self_pid, true, None, elem_a);
        let pid_only_no_elem = resolve_foreground_id(2000, self_pid, true, None, None);
        assert_ne!(pid_only_with_elem.id, 0);
        assert_eq!(pid_only_with_elem.id, pid_only_no_elem.id);

        // Switching window, switching app, or entering a secure field still changes/blocks focus.
        let other_window = resolve_foreground_id(2000, self_pid, true, Some(0x20), elem_a);
        let other_app = resolve_foreground_id(3000, self_pid, true, Some(0x10), elem_a);
        let secure = resolve_foreground_id(
            2000,
            self_pid,
            true,
            Some(0x10),
            Some(AxElementInfo {
                role: Some("AXTextField"),
                subrole: Some("AXSecureTextField"),
            }),
        );
        assert_ne!(base.id, other_window.id);
        assert_ne!(base.id, other_app.id);
        assert_eq!(secure.id, 0);
        assert!(secure.blocked_secure);
    }

    #[test]
    fn semicolon_and_fullwidth_semicolon_trigger_with_exact_backspace_erase_and_swallow() {
        use quicker_domain::{
            apply_key_edit, compile_config, match_typed, typed_terminator, Action, Config,
            ContentSource, ForegroundContext, ImeErasure, MatchKind, MatchSpec, OutputMethod,
            Platform, Rule, Terminator, TriggerMode,
        };

        let mut config = Config::default();
        config.rules.push(Rule {
            id: "semi".into(),
            enabled: true,
            match_spec: MatchSpec {
                kind: MatchKind::Literal,
                value: "hi".into(),
            },
            trigger_mode: TriggerMode::Terminator,
            terminator: Some(Terminator {
                keys: vec!["semicolon".into()],
                consume: true,
            }),
            // macOS always erases with Backspace and ignores ime_erasure.
            ime_erasure: Some(ImeErasure::Escape),
            action: Action::Text {
                method: OutputMethod::Paste,
                source: ContentSource::inline("hello"),
            },
            ..Rule::default()
        });
        config.rules.push(Rule {
            id: "space_only".into(),
            enabled: true,
            match_spec: MatchSpec {
                kind: MatchKind::Literal,
                value: "sp".into(),
            },
            trigger_mode: TriggerMode::Terminator,
            terminator: Some(Terminator {
                keys: vec!["space".into()],
                consume: true,
            }),
            action: Action::Text {
                method: OutputMethod::Paste,
                source: ContentSource::inline("spaced"),
            },
            ..Rule::default()
        });
        let compiled = compile_config(&config).unwrap();
        let ctx = ForegroundContext {
            platform: Platform::Macos,
            process: "com.tencent.xinWeChat".into(),
            bundle_id: "com.tencent.xinWeChat".into(),
        };

        let type_seq = |keys: &[(u16, &str)]| {
            let mut buffer = String::new();
            let mut last = None;
            for &(code, text) in keys {
                let edit = key_edit(key_class(code), Some(text.to_string()), false);
                let previous = typed_terminator(&edit).map(|key| (buffer.clone(), key));
                apply_key_edit(&mut buffer, &edit);
                last = match_typed(
                    &compiled,
                    &buffer,
                    previous.as_ref().map(|(text, key)| (text.as_str(), *key)),
                    &ctx,
                );
            }
            last
        };

        // ASCII ';' and WeChat IME fullwidth '；' both match, swallow terminator, and erase 2 chars.
        for term in [";", "；"] {
            let (matched, swallowed_term) =
                type_seq(&[(4, "h"), (34, "i"), (41, term)]).expect("semicolon rule should match");
            assert_eq!(matched.rule_id, "semi");
            assert_eq!(matched.erase_chars, 2);
            assert_eq!(swallowed_term, Some("semicolon"));
        }

        // Unmatched input with fullwidth '；' passes through (None).
        assert!(type_seq(&[(0, "a"), (11, "b"), (41, "；")]).is_none());
        // Space-only rule does not misfire on fullwidth '；'.
        assert!(type_seq(&[(1, "s"), (35, "p"), (41, "；")]).is_none());
    }

    #[test]
    fn degraded_chromium_focus_matches_normally_and_still_respects_blacklist() {
        use quicker_domain::{
            compile_config, match_typed, Action, Config, ContentSource, ForegroundContext,
            MatchKind, MatchSpec, OutputMethod, Platform, Rule, TriggerMode,
        };
        let resolved = resolve_foreground_id(1552, 1000, true, Some(0xabc), None);
        assert_ne!(resolved.id, 0);
        assert!(resolved.degraded);

        let mut config = Config::default();
        config.rules.push(Rule {
            id: "r1".into(),
            enabled: true,
            match_spec: MatchSpec {
                kind: MatchKind::Literal,
                value: "vst".into(),
            },
            trigger_mode: TriggerMode::Immediate,
            action: Action::Text {
                method: OutputMethod::Paste,
                source: ContentSource::inline("expanded"),
            },
            ..Rule::default()
        });
        let compiled = compile_config(&config).unwrap();
        let edge_ctx = ForegroundContext {
            platform: Platform::Macos,
            process: "com.microsoft.edgemac".into(),
            bundle_id: "com.microsoft.edgemac".into(),
        };
        assert!(match_typed(&compiled, "vst", None, &edge_ctx).is_some());

        // Blacklist still blocks the degraded focus case-insensitively.
        config
            .globals
            .blacklist
            .push("COM.MICROSOFT.EDGEMAC".into());
        let blacklisted = compile_config(&config).unwrap();
        assert!(match_typed(&blacklisted, "vst", None, &edge_ctx).is_none());
    }

    #[test]
    fn moves_with_a_held_button_are_drags() {
        let held = |buttons: &[u32]| buttons.iter().copied().collect::<BTreeSet<_>>();
        assert_eq!(move_event(&held(&[])), (5, 0));
        assert_eq!(move_event(&held(&[0])), (6, 0));
        assert_eq!(move_event(&held(&[1])), (7, 1));
        assert_eq!(move_event(&held(&[2])), (27, 2));
        assert_eq!(move_event(&held(&[4, 1, 0])), (6, 0));
        assert_eq!(move_event(&held(&[3, 1])), (7, 1));
    }

    #[test]
    fn wheel_deltas_become_lines_and_keep_their_remainder() {
        let mut steps = WheelSteps::default();
        assert_eq!(steps.lines(WheelAxis::Vertical, 3, WheelUnit::Clicks), 3);
        assert_eq!(steps.lines(WheelAxis::Vertical, 240, WheelUnit::Delta), 2);
        assert_eq!(steps.lines(WheelAxis::Vertical, -120, WheelUnit::Delta), -1);
        // A touchpad's small deltas add up to whole lines.
        let lines: i32 = (0..15)
            .map(|_| steps.lines(WheelAxis::Vertical, 16, WheelUnit::Delta))
            .sum();
        assert_eq!(lines, 2);
        // The axes keep separate remainders; opposite deltas cancel.
        assert_eq!(steps.lines(WheelAxis::Horizontal, 100, WheelUnit::Delta), 0);
        assert_eq!(
            steps.lines(WheelAxis::Horizontal, -100, WheelUnit::Delta),
            0
        );
        assert_eq!(steps.lines(WheelAxis::Horizontal, 20, WheelUnit::Delta), 0);
        assert_eq!(steps.lines(WheelAxis::Horizontal, 100, WheelUnit::Delta), 1);
        assert_eq!(
            steps.lines(WheelAxis::Vertical, i32::MAX, WheelUnit::Delta),
            i32::MAX / 120
        );
    }

    fn plan(operations: Vec<Operation>) -> ActionPlan {
        ActionPlan {
            steps: operations
                .into_iter()
                .map(|op| Step::new(op, SourceSpan::default()))
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_first_paste_is_written_early_only_after_typed_text() {
        let typed = || Operation::Text {
            text: "a".into(),
            method: OutputMethod::Keys,
        };
        let paste = || Operation::Text {
            text: "b".into(),
            method: OutputMethod::Paste,
        };
        assert!(written_before_erase(&plan(vec![paste()]), 0));
        assert!(written_before_erase(
            &plan(vec![typed(), typed(), paste()]),
            2
        ));
        let copy_first = plan(vec![
            Operation::Hotkey {
                keys: vec![
                    quicker_domain::Key::PlatformPrimary,
                    quicker_domain::Key::named("C"),
                ],
            },
            paste(),
        ]);
        assert!(!written_before_erase(&copy_first, 1));
        let key_first = plan(vec![
            typed(),
            Operation::KeyPress {
                key: quicker_domain::Key::named("Tab"),
            },
            paste(),
        ]);
        assert!(!written_before_erase(&key_first, 2));
    }

    #[test]
    fn unreadable_types_follow_the_restore_policy() {
        use RestorePolicy::*;
        let text = "public.utf8-plain-text";
        let promised = "com.example.promised";
        assert_eq!(backup(Full, promised, true), Backup::Copy);
        assert_eq!(backup(Full, promised, false), Backup::Refuse);
        assert_eq!(backup(BestEffort, promised, false), Backup::Skip);
        assert_eq!(backup(BestEffort, text, false), Backup::Skip);
        assert_eq!(backup(TextOnly, promised, true), Backup::Ignore);
        assert_eq!(backup(TextOnly, promised, false), Backup::Ignore);
        assert_eq!(backup(TextOnly, text, true), Backup::Copy);
        assert_eq!(backup(TextOnly, text, false), Backup::Skip);
        assert!(backup_refused(BestEffort, true, false));
        assert!(!backup_refused(BestEffort, true, true));
        assert!(!backup_refused(BestEffort, false, false));
        assert!(!backup_refused(TextOnly, true, false));
        assert!(!backup_refused(Full, true, false));
    }

    fn run(status: &str, message: &str, side_effects: bool) -> ExecutionResult {
        ExecutionResult {
            id: "r".into(),
            status: status.into(),
            message: message.into(),
            completed_steps: 1,
            side_effects,
        }
    }

    #[test]
    fn runs_get_the_windows_verdicts() {
        assert_eq!(
            verdict(&Ok(run("unknown", "", true))),
            (Outcome::Succeeded, ReasonCode::Ok, 1, true)
        );
        assert_eq!(
            verdict(&Ok(run("cancelled", "Cancelled", true))),
            (Outcome::Cancelled, ReasonCode::Cancelled, 1, true)
        );
        assert_eq!(
            verdict(&Ok(run(
                "failed",
                "Physical input or focus changed; execution stopped",
                false
            ))),
            (Outcome::Skipped, ReasonCode::StaleInput, 1, false)
        );
        assert_eq!(
            verdict(&Ok(run(
                "failed",
                "A physical modifier is held; execution stopped",
                true
            ))),
            (Outcome::Failed, ReasonCode::ModifierHeld, 1, true)
        );
        assert_eq!(
            verdict(&Ok(run("failed", "Execution timeout", false))),
            (Outcome::Failed, ReasonCode::ExecutorTimeout, 1, false)
        );
        assert_eq!(
            verdict(&Err((Stop::Resolve, "bad".into()))),
            (Outcome::Skipped, ReasonCode::ResolveFailed, 0, false)
        );
        assert_eq!(
            verdict(&Err((Stop::Preflight, "Secure Input".into()))),
            (Outcome::Skipped, ReasonCode::PreflightFailed, 0, false)
        );
        assert_eq!(
            verdict(&Err((
                Stop::Execute,
                "A promised/private clipboard format could not be preserved; paste refused before erasure"
                    .into()
            ))),
            (Outcome::Skipped, ReasonCode::ClipboardFormatSkipped, 0, false)
        );
        assert_eq!(
            verdict(&Err((Stop::Execute, "something new".into()))),
            (Outcome::Failed, ReasonCode::Internal, 0, false)
        );
    }

    /// Every fragment matches a message `macos.rs` (or [`platform_block`])
    /// really produces; a reworded message fails here instead of becoming
    /// `Internal`.
    #[test]
    fn reason_fragments_match_the_mac_messages() {
        let mut source = include_str!("macos.rs").to_string();
        for (secure, restarting) in [(true, false), (false, true)] {
            source.push_str(platform_block(secure, restarting).unwrap());
        }
        for (fragment, reason) in REASONS {
            assert!(
                source.contains(fragment),
                "{fragment:?} ({reason:?}) not in macos.rs"
            );
        }
        for message in [
            "Focused application/window/control changed or cannot be verified",
            "Clipboard changed before paste; user's new content preserved",
        ] {
            assert!(source.contains(message), "{message}");
            assert_ne!(reason_for(message), ReasonCode::Internal, "{message}");
        }
    }
}
