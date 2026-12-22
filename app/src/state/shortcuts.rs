//! Keyboard shortcuts.

use leptos::{ev::KeyboardEvent, prelude::*};

/// Calls `run` on Ctrl and a letter, or Cmd and a letter on a Mac.
pub fn on_shortcut(letter: char, run: impl Fn() + Copy + Send + Sync + 'static) {
    Effect::new(move |_| {
        let listener = window_event_listener(leptos::ev::keydown, move |event| {
            if is_shortcut(&event, letter) {
                event.prevent_default();
                run();
            }
        });
        on_cleanup(move || listener.remove());
    });
}

fn is_shortcut(event: &KeyboardEvent, letter: char) -> bool {
    let (control, other) = if is_mac() {
        (event.meta_key(), event.ctrl_key())
    } else {
        (event.ctrl_key(), false)
    };
    control
        && !other
        && !event.shift_key()
        && !event.alt_key()
        && event.key().eq_ignore_ascii_case(&letter.to_string())
}

/// Only for code that runs in the browser.
pub fn is_mac() -> bool {
    window()
        .navigator()
        .platform()
        .is_ok_and(|platform| platform.to_uppercase().contains("MAC"))
}
