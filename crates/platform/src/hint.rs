//! Typing hints (beginner overlay): the input threads report the word being typed to whoever
//! listens, which decides what to show.
//!
//! Off by default. While off, each call costs one atomic load: the key path does nothing else.
//! The listener runs on the input thread, so it must only hand the event on (a channel send).
//! The text is user input: never log it (B-09).
use std::{
    fmt,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
};

/// At most this many characters of the typed text are sent (longer abbreviations are rare).
const SENT_CHARS: usize = 128;

pub enum HintEvent {
    /// `text` is the typed-key buffer, after every check that the key could have matched in
    /// this target (not paused, not protected, not blacklisted). `process` is the target's
    /// process name (Windows) or bundle id (macOS).
    Typed { text: String, process: String },
    /// The buffer was edited without a check of the target (Backspace): show the new text only
    /// if a hint is already showing.
    Edited { text: String },
    /// No hint applies any more (a rule ran, the focus moved, matching paused, a reset key).
    Clear,
}
impl fmt::Debug for HintEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Typed { process, .. } => f
                .debug_struct("Typed")
                .field("process", process)
                .finish_non_exhaustive(),
            Self::Edited { .. } => f.write_str("Edited"),
            Self::Clear => f.write_str("Clear"),
        }
    }
}

type Listener = Box<dyn Fn(HintEvent) + Send + Sync>;
static LISTENER: OnceLock<Listener> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);
/// A `Typed` or `Edited` was sent after the last `Clear`.
static SHOWING: AtomicBool = AtomicBool::new(false);

/// Sets the listener once; later calls are ignored.
pub fn set_listener(listener: impl Fn(HintEvent) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

/// Turns reporting on or off. Turning it off sends a last `Clear`.
pub fn set_enabled(on: bool) {
    if !ENABLED.swap(on, Ordering::SeqCst) || on {
        return;
    }
    clear_always();
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

fn send(event: HintEvent) {
    if let Some(listener) = LISTENER.get() {
        listener(event);
    }
}

fn tail(text: &str) -> String {
    let skip = text.chars().count().saturating_sub(SENT_CHARS);
    text.chars().skip(skip).collect()
}

/// A text key that passed every target check and matched no rule.
pub fn typed(text: &str, process: &str) {
    if !enabled() {
        return;
    }
    if text.is_empty() {
        return clear();
    }
    SHOWING.store(true, Ordering::SeqCst);
    send(HintEvent::Typed {
        text: tail(text),
        process: process.to_string(),
    });
}

/// The buffer changed without a target check (Backspace).
pub fn edited(text: &str) {
    if !enabled() || !SHOWING.load(Ordering::SeqCst) {
        return;
    }
    if text.is_empty() {
        return clear();
    }
    send(HintEvent::Edited { text: tail(text) });
}

/// Nothing to hint. Sent once per hint shown.
pub fn clear() {
    if enabled() && SHOWING.load(Ordering::Relaxed) {
        clear_always();
    }
}

fn clear_always() {
    if SHOWING.swap(false, Ordering::SeqCst) {
        send(HintEvent::Clear);
    }
}

/// Windows mixed-DPI overlay placement helpers, kept platform-independent so unit tests run
/// on every host target.
#[cfg(any(test, windows))]
pub(crate) mod win_overlay {
    /// Window rectangle in screen physical pixels.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct OverlayRect {
        pub x: i32,
        pub y: i32,
        pub width: i32,
        pub height: i32,
    }

    /// Upper bound on `SetWindowPos` retries after `WM_DPICHANGED` overwrites the rect.
    pub(crate) const MAX_SHOW_ATTEMPTS: usize = 3;

    /// Moves a hidden overlay onto the target monitor so `WM_DPICHANGED` fires before layout.
    pub(crate) fn prepare_hidden_on_monitor(
        is_visible: impl FnOnce() -> bool,
        on_same_monitor: impl FnOnce() -> bool,
        move_hidden: impl FnOnce() -> bool,
    ) -> bool {
        if is_visible() || on_same_monitor() {
            return false;
        }
        move_hidden()
    }

    /// Places and shows the overlay, re-applying `target` if `WM_DPICHANGED` rescales it in-flight.
    pub(crate) fn place_and_show_overlay(
        target: OverlayRect,
        is_visible: impl FnOnce() -> bool,
        on_same_monitor: impl FnOnce() -> bool,
        move_hidden: impl FnOnce() -> bool,
        mut apply_show: impl FnMut(OverlayRect) -> bool,
        mut current_rect: impl FnMut() -> Option<OverlayRect>,
    ) -> bool {
        if !is_visible() && !on_same_monitor() {
            let _ = move_hidden();
        }
        for _ in 0..MAX_SHOW_ATTEMPTS {
            if !apply_show(target) {
                return false;
            }
            match current_rect() {
                None => return true,
                Some(actual) if actual == target => return true,
                Some(_) => {}
            }
        }
        true
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::cell::Cell;

        #[test]
        fn hidden_150_to_100_with_deferred_dpichanged_reapplies_exact_target() {
            let target = OverlayRect {
                x: 2000,
                y: 194,
                width: 448,
                height: 240,
            };
            let moved_hidden = Cell::new(false);
            let show_calls = Cell::new(0usize);
            let actual = Cell::new(OverlayRect {
                x: 100,
                y: 100,
                width: 672,
                height: 360,
            });

            let ok = place_and_show_overlay(
                target,
                || false,
                || false,
                || {
                    moved_hidden.set(true);
                    true
                },
                |rect| {
                    let n = show_calls.get() + 1;
                    show_calls.set(n);
                    if n == 1 {
                        // Simulate tao's WM_DPICHANGED rescaling by 100% / 150% = 2/3.
                        actual.set(OverlayRect {
                            x: rect.x,
                            y: rect.y,
                            width: (rect.width * 2) / 3,
                            height: (rect.height * 2) / 3,
                        });
                    } else {
                        actual.set(rect);
                    }
                    true
                },
                || Some(actual.get()),
            );

            assert!(ok);
            assert!(moved_hidden.get());
            assert_eq!(show_calls.get(), 2);
            assert_eq!(actual.get(), target);
        }

        #[test]
        fn hidden_150_to_100_when_move_hidden_already_switched_dpi_shows_once() {
            let target = OverlayRect {
                x: 2000,
                y: 194,
                width: 448,
                height: 240,
            };
            let moved_hidden = Cell::new(false);
            let show_calls = Cell::new(0usize);
            let actual = Cell::new(target);

            let ok = place_and_show_overlay(
                target,
                || false,
                || false,
                || {
                    moved_hidden.set(true);
                    true
                },
                |rect| {
                    show_calls.set(show_calls.get() + 1);
                    actual.set(rect);
                    true
                },
                || Some(actual.get()),
            );

            assert!(ok);
            assert!(moved_hidden.get());
            assert_eq!(show_calls.get(), 1);
        }

        #[test]
        fn visible_100_to_150_skips_hidden_move_and_recovers_from_inflation() {
            let target = OverlayRect {
                x: 2800,
                y: 291,
                width: 672,
                height: 360,
            };
            let moved_hidden = Cell::new(false);
            let show_calls = Cell::new(0usize);
            let actual = Cell::new(OverlayRect {
                x: 100,
                y: 100,
                width: 448,
                height: 240,
            });

            let ok = place_and_show_overlay(
                target,
                || true,
                || false,
                || {
                    moved_hidden.set(true);
                    true
                },
                |rect| {
                    let n = show_calls.get() + 1;
                    show_calls.set(n);
                    if n == 1 {
                        // Simulate tao's WM_DPICHANGED inflating by 1.5x.
                        actual.set(OverlayRect {
                            x: rect.x + 12,
                            y: rect.y + 8,
                            width: (rect.width * 3) / 2,
                            height: (rect.height * 3) / 2,
                        });
                    } else {
                        actual.set(rect);
                    }
                    true
                },
                || Some(actual.get()),
            );

            assert!(ok);
            assert!(!moved_hidden.get());
            assert_eq!(show_calls.get(), 2);
            assert_eq!(actual.get(), target);
        }

        #[test]
        fn same_monitor_skips_hidden_move_and_shows_once() {
            let target = OverlayRect {
                x: 1200,
                y: 194,
                width: 448,
                height: 240,
            };
            let moved_hidden = Cell::new(false);
            let show_calls = Cell::new(0usize);

            let ok = place_and_show_overlay(
                target,
                || false,
                || true,
                || {
                    moved_hidden.set(true);
                    true
                },
                |_| {
                    show_calls.set(show_calls.get() + 1);
                    true
                },
                || Some(target),
            );

            assert!(ok);
            assert!(!moved_hidden.get());
            assert_eq!(show_calls.get(), 1);
        }

        #[test]
        fn stops_after_max_attempts_even_if_rect_never_matches() {
            let target = OverlayRect {
                x: 10,
                y: 20,
                width: 300,
                height: 200,
            };
            let show_calls = Cell::new(0usize);

            let ok = place_and_show_overlay(
                target,
                || true,
                || true,
                || false,
                |_| {
                    show_calls.set(show_calls.get() + 1);
                    true
                },
                || {
                    Some(OverlayRect {
                        x: 10,
                        y: 20,
                        width: 299,
                        height: 200,
                    })
                },
            );

            assert!(ok);
            assert_eq!(show_calls.get(), MAX_SHOW_ATTEMPTS);
        }

        #[test]
        fn returns_false_immediately_when_apply_show_fails() {
            let target = OverlayRect {
                x: 10,
                y: 20,
                width: 300,
                height: 200,
            };
            let show_calls = Cell::new(0usize);

            let ok = place_and_show_overlay(
                target,
                || true,
                || true,
                || false,
                |_| {
                    show_calls.set(show_calls.get() + 1);
                    false
                },
                || None,
            );

            assert!(!ok);
            assert_eq!(show_calls.get(), 1);
        }

        #[test]
        fn prepare_hidden_on_monitor_respects_visibility_and_monitor_match() {
            assert!(!prepare_hidden_on_monitor(|| true, || false, || true));
            assert!(!prepare_hidden_on_monitor(|| false, || true, || true));
            assert!(prepare_hidden_on_monitor(|| false, || false, || true));
            assert!(!prepare_hidden_on_monitor(|| false, || false, || false));
        }
    }
}
