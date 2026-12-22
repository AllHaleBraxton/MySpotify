//! Reads query parameters the way the original did, with its error answers.

use std::{collections::HashMap, convert::Infallible, ops::RangeInclusive};

use axum::{
    extract::{FromRequestParts, Query},
    http::request::Parts,
};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use shared::stats::{Interval, TimeSplit};

use crate::api::ApiError;

pub struct Params(HashMap<String, String>);

impl<S: Send + Sync> FromRequestParts<S> for Params {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        Ok(Self(
            Query::try_from_uri(&parts.uri)
                .map(|Query(params)| params)
                .unwrap_or_default(),
        ))
    }
}

impl Params {
    /// Empty parameters count as missing.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    /// `end` is now unless it is given.
    pub fn interval(&self) -> Result<Interval, ApiError> {
        Ok(Interval {
            start: self.date("start")?.ok_or(ApiError::Malformed)?,
            end: self.date("end")?.unwrap_or_else(Utc::now),
        })
    }

    /// Only if both ends are given.
    pub fn optional_interval(&self) -> Result<Option<Interval>, ApiError> {
        Ok(self
            .date("start")?
            .zip(self.date("end")?)
            .map(|(start, end)| Interval { start, end }))
    }

    pub fn split(&self) -> Result<TimeSplit, ApiError> {
        self.get("timeSplit").map_or(Ok(TimeSplit::Day), |split| {
            split.parse().map_err(|_| ApiError::Malformed)
        })
    }

    pub fn number(
        &self,
        name: &str,
        allowed: RangeInclusive<i64>,
    ) -> Result<Option<i64>, ApiError> {
        self.get(name)
            .map(|text| {
                text.parse()
                    .ok()
                    .filter(|number| allowed.contains(number))
                    .ok_or(ApiError::Malformed)
            })
            .transpose()
    }

    fn date(&self, name: &str) -> Result<Option<DateTime<Utc>>, ApiError> {
        self.get(name)
            .map(|text| parse_date(text).ok_or(ApiError::Malformed))
            .transpose()
    }
}

/// ISO dates with optional time and offset, in UTC unless they say otherwise.
fn parse_date(text: &str) -> Option<DateTime<Utc>> {
    if let Ok(date) = DateTime::parse_from_rfc3339(text) {
        return Some(date.to_utc());
    }
    let day = |text: &str| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok();
    let midnight = match text.len() {
        4 => day(&format!("{text}-01-01")),
        7 => day(&format!("{text}-01")),
        _ => day(text),
    };
    midnight
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .or_else(|| {
            ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M"]
                .iter()
                .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())
        })
        .map(|date| date.and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_date_formats_that_widgets_use() {
        for (text, expected) in [
            ("2024-10-20", "2024-10-20T00:00:00Z"),
            ("2024-10", "2024-10-01T00:00:00Z"),
            ("2024", "2024-01-01T00:00:00Z"),
            ("2024-10-20T13:30:00.250Z", "2024-10-20T13:30:00.250Z"),
            ("2024-10-20T13:30:00+02:00", "2024-10-20T11:30:00Z"),
            ("2024-10-20T13:30", "2024-10-20T13:30:00Z"),
        ] {
            assert_eq!(parse_date(text), expected.parse().ok(), "{text}");
        }
        for text in ["yesterday", "2024-13-01", "20", "é024"] {
            assert_eq!(parse_date(text), None, "{text}");
        }
    }
}
