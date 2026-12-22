//! White boxes with a title.

use leptos::prelude::*;

use crate::ui::InfoHint;

#[component]
pub fn Card(
    #[prop(into)] title: String,
    /// Explains the title.
    #[prop(optional)]
    info: Option<&'static str>,
    /// Next to the title, on the other side
    #[prop(optional)]
    right: Option<AnyView>,
    #[prop(optional)] no_border: bool,
    #[prop(optional)] class: &'static str,
    #[prop(optional)] content_class: &'static str,
    children: Children,
) -> impl IntoView {
    view! {
        <div class=format!("title-card {class}") class:title-card-noborder=no_border>
            <div class="title-card-container">
                <div class="title-card-title">
                    <div class="title-card-left">
                        <h3 class="text text-big">{title}</h3>
                        {info.map(|info| view! { <InfoHint text=info /> })}
                    </div>
                    <div>{right}</div>
                </div>
                <div class=format!("title-card-content {content_class}")>{children()}</div>
            </div>
        </div>
    }
    .into_any()
}

/// The class gives the height.
#[component]
pub fn ChartCard(
    #[prop(into)] title: Signal<String>,
    #[prop(optional)] right: Option<AnyView>,
    class: &'static str,
    children: Children,
) -> impl IntoView {
    view! {
        <div class=format!("paper chart-card {class}")>
            <div class="chart-card-title">
                <span class="text text-big text-bold">{title}</span>
                {right}
            </div>
            <div class="chart-card-content">{children()}</div>
        </div>
    }
    .into_any()
}
