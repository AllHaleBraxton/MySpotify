//! Draws a chart, and what it says about the point under the mouse.

use std::sync::Arc;

use leptos::{
    ev::{KeyboardEvent, PointerEvent},
    html,
    prelude::*,
};

use super::{
    curve::curve,
    plan::{Plan, Series, Shape},
    ruler::Ruler,
};
use crate::ui::size_of;

/// Between the point and its explanation.
const TIP_DISTANCE: f64 = 10.0;
/// Below the axis, for labels
const LABEL_DISTANCE: f64 = 8.0;

/// What a chart says about a point.
#[derive(Debug, Clone, PartialEq)]
pub struct Tip {
    pub title: String,
    pub lines: Vec<TipLine>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TipLine {
    /// The one of the series, if there are several.
    pub color: Option<&'static str>,
    pub text: String,
}

impl Tip {
    pub fn new(title: String, text: String) -> Self {
        Self {
            title,
            lines: vec![TipLine { color: None, text }],
        }
    }
}

/// Fills its parent.
#[component]
pub fn Chart(
    /// Read out instead of the drawing
    label: &'static str,
    shape: Shape,
    series: Vec<Series>,
    #[prop(into)] x_label: Callback<usize, String>,
    #[prop(into)] y_label: Callback<f64, String>,
    #[prop(into)] tip: Callback<usize, Option<Tip>>,
    /// In place of the labels of points, below the origin
    #[prop(optional, into)]
    picture: Option<Callback<usize, AnyView>>,
) -> impl IntoView {
    let node = NodeRef::<html::Div>::new();
    let size = size_of(node);
    let series = Arc::new(series);
    let plan = {
        let series = series.clone();
        Memo::new(move |_| {
            let size = size.get();
            if size.0 <= 0.0 {
                return None;
            }
            let ruler = Ruler::new();
            Plan::new(
                shape,
                &series,
                size,
                |index| match picture {
                    Some(_) => index.to_string(),
                    None => x_label.run(index),
                },
                |value| y_label.run(value),
                |text, bold| ruler.width(text, bold),
            )
        })
    };
    // The point, and how high the mouse is
    let active = RwSignal::new(None::<(usize, f64)>);
    let active_index = Memo::new(move |_| active.get().map(|(index, _)| index));

    let point = move |event: PointerEvent| {
        let Some(node) = node.get_untracked() else {
            return;
        };
        let rect = node.get_bounding_client_rect();
        let x = f64::from(event.client_x()) - rect.left();
        let y = f64::from(event.client_y()) - rect.top();
        let plan = plan.read_untracked();
        let index = plan.as_ref().and_then(|plan| plan.index_at(x, y));
        active.set(index.map(|index| (index, y)));
    };
    let leave = move |event: PointerEvent| {
        // Fingers leave at once, but want to read.
        if event.pointer_type() == "mouse" {
            active.set(None);
        }
    };
    let step = move |event: KeyboardEvent| {
        let plan = plan.read_untracked();
        let Some(plan) = plan.as_ref() else {
            return;
        };
        let last = plan.xs.len() - 1;
        let index = active_index.get_untracked();
        let index = match event.key().as_str() {
            "ArrowRight" => index.map_or(0, |index| (index + 1).min(last)),
            "ArrowLeft" => index.map_or(last, |index| index.saturating_sub(1)),
            _ => return,
        };
        event.prevent_default();
        active.set(Some((index, plan.height / 3.0)));
    };

    view! {
        <div
            class="chart"
            node_ref=node
            role="group"
            aria-label=label
            tabindex="0"
            on:pointermove=point
            on:pointerdown=point
            on:pointerleave=leave
            on:keydown=step
            on:blur=move |_| active.set(None)
        >
            {move || {
                let plan = plan.get()?;
                Some(
                    view! {
                        <svg width=plan.width height=plan.height aria-hidden="true">
                            {cursor(plan.clone(), active_index)} {marks(&plan, &series)}
                            {dots(plan.clone(), series.clone(), active_index)}
                            {x_axis(&plan, picture)} {y_axis(&plan)}
                        </svg>
                    },
                )
            }}
            <TipBox plan=plan active=active tip=tip />
        </div>
    }
}

fn marks(plan: &Plan, series: &[Series]) -> impl IntoView + use<> {
    let colors = series.iter().map(|series| series.color).enumerate();
    colors
        .map(|(number, color)| match plan.shape {
            Shape::Bars => plan.edges[number]
                .iter()
                .enumerate()
                .filter(|(_, (high, low))| high < low)
                .map(|(index, (high, low))| {
                    let (x, width) = plan.bar(index);
                    let height = low - high;
                    view! { <rect x=x y=*high width=width height=height fill=color></rect> }
                })
                .collect_view()
                .into_any(),
            Shape::Line => {
                let points = plan.points(number);
                if let [(x, y)] = points[..] {
                    return view! { <circle cx=x cy=y r="4" fill=color></circle> }.into_any();
                }
                let path = curve(&points, 'M');
                view! { <path d=path fill="none" stroke=color stroke-width="2"></path> }.into_any()
            }
            Shape::Areas => {
                let line = curve(&plan.points(number), 'M');
                let area = format!("{line}{}Z", curve(&plan.points_back(number), 'L'));
                view! {
                    <path d=area fill=color fill-opacity="0.6"></path>
                    <path d=line fill="none" stroke=color></path>
                }
                .into_any()
            }
        })
        .collect_view()
}

/// Marks the point under the mouse.
fn cursor(plan: Plan, active: Memo<Option<usize>>) -> impl IntoView {
    move || {
        let index = active.get()?;
        let x = *plan.xs.get(index)?;
        let (width, inset) = match plan.shape {
            Shape::Bars => (plan.band, 0.5),
            Shape::Line | Shape::Areas => (1.0, 0.0),
        };
        Some(view! {
            <rect
                x=x - width / 2.0
                y=plan.top + inset
                width=width
                height=plan.bottom - plan.top - 2.0 * inset
                fill="#ccc"
            ></rect>
        })
    }
}

fn dots(plan: Plan, series: Arc<Vec<Series>>, active: Memo<Option<usize>>) -> impl IntoView {
    move || {
        let index = active.get()?;
        let x = *plan.xs.get(index)?;
        if plan.shape == Shape::Bars {
            return None;
        }
        let dots = series.iter().zip(&plan.edges).filter_map(|(series, edges)| {
            let (y, _) = *edges.get(index)?;
            Some(view! {
                <circle cx=x cy=y r="4" fill=series.color stroke="#fff" stroke-width="2"></circle>
            })
        });
        Some(dots.collect_view())
    }
}

fn x_axis(plan: &Plan, picture: Option<Callback<usize, AnyView>>) -> impl IntoView + use<> {
    let (left, right, bottom) = (plan.left, plan.right, plan.bottom);
    let labels = plan.x_labels.iter().map(|label| {
        let text = match picture {
            Some(picture) => {
                let place = format!(
                    "translate({:.3} {:.3})",
                    label.position,
                    bottom + LABEL_DISTANCE
                );
                view! { <g transform=place>{picture.run(label.index)}</g> }.into_any()
            }
            None => view! {
                <text x=label.position y=bottom + LABEL_DISTANCE dy="0.71em" text-anchor="middle">
                    {label.text.clone()}
                </text>
            }
            .into_any(),
        };
        view! {
            <line x1=label.mark y1=bottom + 6.0 x2=label.mark y2=bottom></line>
            {text}
        }
    });
    view! {
        <g class="chart-axis chart-axis-x">
            <line x1=left y1=bottom x2=right y2=bottom></line>
            {labels.collect_view()}
        </g>
    }
}

fn y_axis(plan: &Plan) -> impl IntoView + use<> {
    let (left, top, bottom) = (plan.left, plan.top, plan.bottom);
    let labels = plan.y_labels.iter().map(|label| {
        view! {
            <line x1=left - 6.0 y1=label.mark x2=left y2=label.mark></line>
            <text x=left - LABEL_DISTANCE y=label.position dy="0.355em" text-anchor="end">
                {label.text.clone()}
            </text>
        }
    });
    view! {
        <g class="chart-axis">
            <line x1=left y1=top x2=left y2=bottom></line>
            {labels.collect_view()}
        </g>
    }
}

/// Next to the point, on the side where there is room.
#[component]
fn TipBox(
    plan: Memo<Option<Plan>>,
    active: RwSignal<Option<(usize, f64)>>,
    tip: Callback<usize, Option<Tip>>,
) -> impl IntoView {
    let node = NodeRef::<html::Div>::new();
    let active_index = Memo::new(move |_| active.get().map(|(index, _)| index));
    // The last one stays, so that the next one glides from there.
    let shown = Memo::new(move |last: Option<&Option<Tip>>| match active_index.get() {
        Some(index) => tip.run(index),
        None => last.cloned().flatten(),
    });
    Effect::new(move |_| {
        shown.track();
        let Some((index, y)) = active.get() else {
            return;
        };
        // Its size is known when the texts are there.
        request_animation_frame(move || {
            let (Some(Some(node)), Some(Some(plan))) =
                (node.try_get_untracked(), plan.try_get_untracked())
            else {
                return;
            };
            let Some(x) = plan.xs.get(index) else {
                return;
            };
            let place = |position: f64, size: i32, start: f64, end: f64| {
                let after = position + TIP_DISTANCE;
                let place = if after + f64::from(size) > end {
                    position - f64::from(size) - TIP_DISTANCE
                } else {
                    after
                };
                place.max(start)
            };
            let x = place(*x, node.offset_width(), plan.left, plan.right);
            let y = place(y, node.offset_height(), plan.top, plan.bottom);
            let style = format!("transform: translate({x}px, {y}px)");
            let _ = node.set_attribute("style", &style);
        });
    });
    view! {
        <div
            class="chart-tip"
            class:chart-tip-shown=move || active.read().is_some() && shown.read().is_some()
            role="status"
            node_ref=node
        >
            {move || {
                shown
                    .get()
                    .map(|tip| {
                        view! {
                            <div class="tooltip">
                                <div class="tooltip-title">{tip.title}</div>
                                <div class="tooltip-content">
                                    {tip
                                        .lines
                                        .into_iter()
                                        .map(|line| {
                                            view! {
                                                <div
                                                    class="tooltip-content-item"
                                                    style:color=line.color
                                                >
                                                    {line.text}
                                                </div>
                                            }
                                        })
                                        .collect_view()}
                                </div>
                            </div>
                        }
                    })
            }}
        </div>
    }
}
