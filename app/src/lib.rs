//! Your Spotify: the Leptos application, built once as a server library
//! (`ssr`) and once as the browser bundle (`hydrate`).
// The types of nested views are deeper than the default of 128 allows.
#![recursion_limit = "256"]

pub mod api;
pub mod app;
mod charts;
mod components;
mod numbers;
mod pages;
#[cfg(feature = "ssr")]
pub mod server;
pub mod state;
mod ui;
mod upload;

#[cfg(feature = "hydrate")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate() {
    console_error_panic_hook::set_once();
    leptos::mount::hydrate_body(app::App);
}
