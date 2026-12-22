//! `/artist/{id}` and `/album/{id}` are pages, and also part of the REST API.
//! The `Accept` header tells which one is wanted.

use axum::{
    extract::{MatchedPath, Request},
    http::{HeaderMap, HeaderValue, Method, header},
    response::Response,
};

pub const SHARED_ROUTES: [&str; 2] = ["/artist/{id}", "/album/{id}"];

/// Browsers name `text/html` when someone opens an address. Programs do not,
/// and get JSON, as before there were pages here.
pub fn accepts_html(headers: &HeaderMap) -> bool {
    let html = preference(headers, "text/html");
    html > 0.0 && html > preference(headers, "application/json")
}

/// The weight of a type that is named itself, and not as `*/*`.
fn preference(headers: &HeaderMap, wanted: &str) -> f32 {
    headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|range| {
            let mut parts = range.split(';').map(str::trim);
            if !parts.next()?.eq_ignore_ascii_case(wanted) {
                return None;
            }
            let weight = parts.find_map(|part| part.strip_prefix("q="));
            Some(weight.map_or(1.0, |weight| weight.parse().unwrap_or(0.0)))
        })
        .fold(0.0, f32::max)
}

pub fn is_shared(request: &Request) -> bool {
    let route = request.extensions().get::<MatchedPath>();
    route.is_some_and(|route| SHARED_ROUTES.contains(&route.as_str()))
}

pub fn wants_page(request: &Request) -> bool {
    matches!(*request.method(), Method::GET | Method::HEAD) && accepts_html(request.headers())
}

/// Caches must not give a page to a program.
pub fn mark(response: &mut Response) {
    response
        .headers_mut()
        .append(header::VARY, HeaderValue::from_static("accept"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(accept: &[&'static str]) -> bool {
        let headers = accept
            .iter()
            .map(|value| (header::ACCEPT, HeaderValue::from_static(value)))
            .collect();
        accepts_html(&headers)
    }

    #[test]
    fn only_browsers_get_pages() {
        let firefox = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
        assert!(html(&[firefox]));
        assert!(html(&["application/json;q=0.5, Text/HTML;q=0.6"]));
        assert!(html(&["application/json;q=0.5", "text/html"]));

        assert!(!html(&[]));
        assert!(!html(&["*/*"]));
        assert!(!html(&["application/json"]));
        // axios
        assert!(!html(&["application/json, text/plain, */*"]));
        assert!(!html(&["application/json, text/html"]));
        assert!(!html(&["text/html;q=0"]));
        assert!(!html(&["text/html;q=x"]));
    }
}
