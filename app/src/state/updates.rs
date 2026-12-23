//! Lets pages that stay open show newer plays.

use std::time::Duration;

use leptos::prelude::*;

use super::State;

const CHECK_EVERY: Duration = Duration::from_secs(60);
/// While someone looks at the page
const UPDATE_EVERY_MS: f64 = 10.0 * 60_000.0;
/// When someone comes back to it
const AWAY_MS: f64 = 60_000.0;

impl State {
    /// Called once. Pages update only while they are scrolled to the top,
    /// because lists start again and would lose the place of their reader.
    pub fn update_open_pages(self) {
        Effect::new(move |_| {
            let last = StoredValue::new(js_sys::Date::now());
            let update_after = move |ms: f64| {
                let is_read = window().scroll_y().unwrap_or_default() > 0.0;
                let age = js_sys::Date::now() - last.get_value();
                if !document().hidden() && !is_read && age >= ms {
                    last.set_value(js_sys::Date::now());
                    self.updates
                        .update(|updates| *updates = updates.wrapping_add(1));
                }
            };
            set_interval(move || update_after(UPDATE_EVERY_MS), CHECK_EVERY);
            window_event_listener_untyped("visibilitychange", move |_| update_after(AWAY_MS));
        });
    }
}
