//! Measures texts, to know which labels fit.

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

pub struct Ruler {
    context: Option<CanvasRenderingContext2d>,
    font: String,
}

impl Ruler {
    /// For texts in the font of the page.
    pub fn new() -> Self {
        let canvas = document()
            .create_element("canvas")
            .ok()
            .and_then(|canvas| canvas.dyn_into::<HtmlCanvasElement>().ok());
        let context = canvas
            .and_then(|canvas| canvas.get_context("2d").ok().flatten())
            .and_then(|context| context.dyn_into::<CanvasRenderingContext2d>().ok());
        let font = document()
            .body()
            .and_then(|body| window().get_computed_style(&body).ok().flatten())
            .and_then(|style| style.get_property_value("font-family").ok());
        Self {
            context,
            font: font.unwrap_or_else(|| "sans-serif".to_owned()),
        }
    }

    pub fn width(&self, text: &str, bold: bool) -> f64 {
        let weight = if bold { "bold" } else { "normal" };
        self.context
            .as_ref()
            .and_then(|context| {
                context.set_font(&format!("{weight} 16px {}", self.font));
                context.measure_text(text).ok()
            })
            .map_or_else(
                || 9.0 * f64::from(u32::try_from(text.chars().count()).unwrap_or(u32::MAX)),
                |size| size.width(),
            )
    }
}
