//! Charts drawn as SVG. They look and behave like the ones that Recharts drew
//! for the original, including where the numbers on the axes are.

mod axis;
mod colors;
mod curve;
mod periods;
mod plan;
mod ruler;
mod view;

pub use self::{
    colors::color,
    periods::{Slot, fill, long_name, short_name},
    plan::{Series, Shape},
    view::{Chart, Tip, TipLine},
};
