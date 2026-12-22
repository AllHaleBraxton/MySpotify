//! Plain HTTP routes. The app's own pages use server functions (`crate::api`)
//! for everything that is not here.

pub mod health;
pub mod import;
pub mod metrics;
pub mod oauth;
pub mod params;
pub mod rest;
pub mod shapes;
