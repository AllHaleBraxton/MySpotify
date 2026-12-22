//! What this browser remembers. It may refuse to, then nothing is remembered.

use leptos::prelude::*;

const REMEMBER_ME: &str = "remember-me";

/// Whether to go to Spotify's login without asking.
pub fn remembers_login() -> bool {
    storage()
        .and_then(|storage| storage.get_item(REMEMBER_ME).ok().flatten())
        .is_some_and(|value| value == "true")
}

pub fn remember_login(remember: bool) {
    let Some(storage) = storage() else {
        return;
    };
    let _ = if remember {
        storage.set_item(REMEMBER_ME, "true")
    } else {
        storage.remove_item(REMEMBER_ME)
    };
}

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}
