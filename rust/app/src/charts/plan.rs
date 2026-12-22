//! Computes where everything goes in a chart.

use super::axis::{exact_ticks, fitting_labels, nice_ticks};

const MARGIN: f64 = 5.0;
/// Below the chart, for the labels.
const X_AXIS_HEIGHT: f64 = 30.0;
/// Between the chart and the labels of the other axis.
const Y_LABEL_GAP: f64 = 8.0;
const LABEL_HEIGHT: f64 = 18.0;
const TICKS: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// From zero, stacked if there are several series.
    Bars,
    /// From the smallest to the greatest value.
    Line,
    /// Stacked shares of one.
    Areas,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub color: &'static str,
    /// One for each point.
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    /// Where the mark on the axis is
    pub mark: f64,
    /// Where the text is, which can differ at the end
    pub position: f64,
    pub index: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub shape: Shape,
    pub width: f64,
    pub height: f64,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    /// How much room one point has
    pub band: f64,
    /// The middle of each point
    pub xs: Vec<f64>,
    /// For each series, the upper and lower edge of each point
    pub edges: Vec<Vec<(f64, f64)>>,
    pub x_labels: Vec<Label>,
    pub y_labels: Vec<Label>,
}

impl Plan {
    /// `None` if there is no room.
    pub fn new(
        shape: Shape,
        series: &[Series],
        (width, height): (f64, f64),
        x_label: impl Fn(usize) -> String,
        y_label: impl Fn(f64) -> String,
        // Width of a text, and whether it is bold
        measure: impl Fn(&str, bool) -> f64,
    ) -> Option<Self> {
        let count = series.iter().map(|series| series.values.len()).max()?;
        if count == 0 {
            return None;
        }
        let stacked = stack(series, count);
        let highs = stacked.iter().flatten().map(|(high, _)| *high);
        let max = highs.clone().fold(f64::NEG_INFINITY, f64::max);
        let ticks = match shape {
            Shape::Bars => nice_ticks(0.0, max.max(0.0), TICKS),
            Shape::Line => exact_ticks(highs.fold(f64::INFINITY, f64::min), max, TICKS),
            Shape::Areas => exact_ticks(0.0, 1.0, TICKS),
        };
        let texts: Vec<_> = ticks.iter().map(|tick| y_label(*tick)).collect();
        let axis = if shape == Shape::Areas {
            60.0
        } else {
            let widest = texts
                .iter()
                .map(|text| measure(text, false))
                .fold(0.0, f64::max);
            (widest + Y_LABEL_GAP).round()
        };

        let (left, right) = (MARGIN + axis, width - MARGIN);
        let (top, bottom) = (MARGIN, height - MARGIN - X_AXIS_HEIGHT);
        if right <= left || bottom <= top {
            return None;
        }

        let first = ticks.first().copied()?;
        let last = ticks.last().copied()?;
        let y = |value: f64| {
            let share = if first == last {
                0.5
            } else {
                (value - first) / (last - first)
            };
            bottom - (bottom - top) * share
        };
        let points = as_float(count);
        let band = match shape {
            Shape::Bars => (right - left) / points,
            _ if count == 1 => right - left,
            _ => (right - left) / (points - 1.0),
        };
        let start = if shape == Shape::Bars || count == 1 {
            left + band / 2.0
        } else {
            left
        };
        let xs: Vec<_> = (0..count)
            .map(|index| start + band * as_float(index))
            .collect();

        let x_texts = |index| x_label(index);
        let x_labels = fitting_labels(&xs, |index| measure(&x_texts(index), true), width)
            .into_iter()
            .map(|(index, position)| Label {
                text: x_texts(index),
                mark: xs[index],
                position,
                index,
            })
            .collect();
        // From top to bottom, so that the positions ascend from the axis
        let y_marks: Vec<_> = ticks.iter().map(|tick| height - y(*tick)).collect();
        let y_labels = fitting_labels(&y_marks, |_| LABEL_HEIGHT, height)
            .into_iter()
            .map(|(index, position)| Label {
                text: texts[index].clone(),
                mark: height - y_marks[index],
                position: height - position,
                index,
            })
            .collect();

        let edges = stacked
            .iter()
            .map(|points| {
                let edges = points.iter().map(|(high, low)| (y(*high), y(*low)));
                edges.collect()
            })
            .collect();
        Some(Self {
            shape,
            width,
            height,
            left,
            right,
            top,
            bottom,
            band,
            xs,
            edges,
            x_labels,
            y_labels,
        })
    }

    /// The point at a position in the chart.
    pub fn index_at(&self, x: f64, y: f64) -> Option<usize> {
        if !(self.left..=self.right).contains(&x) || !(self.top..=self.bottom).contains(&y) {
            return None;
        }
        let distance = |index: &usize| (self.xs[*index] - x).abs();
        (0..self.xs.len()).min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    /// Left edge and width of the bars of a point.
    pub fn bar(&self, index: usize) -> (f64, f64) {
        let left = self.left + self.band * as_float(index);
        let width = self.band * 0.8;
        // Whole pixels, unless there are fewer than one
        let width = if width > 1.0 { width.floor() } else { width };
        (left + self.band * 0.1, width)
    }

    pub fn points(&self, series: usize) -> Vec<(f64, f64)> {
        let edges = self.edges.get(series).into_iter().flatten();
        let xs = self.xs.iter().copied();
        xs.zip(edges).map(|(x, (high, _))| (x, *high)).collect()
    }

    /// The lower edge, from right to left.
    pub fn points_back(&self, series: usize) -> Vec<(f64, f64)> {
        let edges = self.edges.get(series).into_iter().flatten();
        let xs = self.xs.iter().copied();
        let mut points: Vec<_> = xs.zip(edges).map(|(x, (_, low))| (x, *low)).collect();
        points.reverse();
        points
    }
}

/// Upper and lower value of each point of each series.
fn stack(series: &[Series], count: usize) -> Vec<Vec<(f64, f64)>> {
    let mut sums = vec![0.0; count];
    series
        .iter()
        .map(|series| {
            let values = series.values.iter().zip(&mut sums);
            values
                .map(|(value, sum)| {
                    let low = *sum;
                    *sum += value;
                    (*sum, low)
                })
                .collect()
        })
        .collect()
}

fn as_float(count: usize) -> f64 {
    u32::try_from(count).map_or(f64::MAX, f64::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(shape: Shape, series: &[&[f64]]) -> Option<Plan> {
        let series: Vec<_> = series
            .iter()
            .map(|values| Series {
                color: "red",
                values: values.to_vec(),
            })
            .collect();
        Plan::new(
            shape,
            &series,
            (527.0, 244.0),
            |index| index.to_string(),
            |value| value.to_string(),
            |text, _| 8.9 * as_float(text.chars().count()),
        )
    }

    /// The numbers are from the original, at the same size.
    #[test]
    fn bars_are_where_the_original_has_them() {
        let values = [4., 3., 2., 2., 2., 2., 1., 1., 1., 1., 1.];
        let Some(plan) = plan(Shape::Bars, &[&values]) else {
            unreachable!("there is room")
        };
        assert_eq!((plan.left, plan.right, plan.bottom), (22.0, 522.0, 209.0));
        let (x, width) = plan.bar(1);
        assert!((x - 72.0).abs() < 1e-3);
        assert_eq!(width, 36.0);
        assert_eq!(plan.edges[0][1], (56.0, 209.0));
        let labels: Vec<_> = plan.y_labels.iter().map(|label| label.position).collect();
        assert_eq!(labels, [209.0, 158.0, 107.0, 56.0, 9.0]);
        assert_eq!(plan.index_at(73.0, 100.0), Some(1));
        assert_eq!(plan.index_at(73.0, 220.0), None);
    }

    #[test]
    fn lines_use_the_whole_width() {
        let plan = plan(Shape::Line, &[&[5.0, 9.0, 7.0]]);
        let Some(plan) = plan else {
            unreachable!("there is room")
        };
        assert_eq!(plan.xs.first(), Some(&plan.left));
        assert_eq!(plan.xs.last(), Some(&plan.right));
        assert_eq!(plan.edges[0][0].0, plan.bottom);
        assert_eq!(plan.edges[0][1].0, plan.top);
        assert_eq!(plan.index_at(plan.left + 1.0, 50.0), Some(0));
    }

    #[test]
    fn series_are_stacked() {
        let plan = plan(Shape::Areas, &[&[0.25, 1.0], &[0.75, 0.0]]);
        let edges = plan.map(|plan| plan.edges);
        assert_eq!(
            edges,
            Some(vec![
                vec![(158.0, 209.0), (5.0, 209.0)],
                vec![(5.0, 158.0), (5.0, 5.0)],
            ])
        );
    }

    #[test]
    fn nothing_or_no_room_makes_no_chart() {
        assert_eq!(plan(Shape::Line, &[]), None);
        assert_eq!(plan(Shape::Bars, &[&[]]), None);
        let tiny = Plan::new(
            Shape::Bars,
            &[Series {
                color: "red",
                values: vec![1.0],
            }],
            (10.0, 10.0),
            |_| String::new(),
            |_| String::new(),
            |_, _| 0.0,
        );
        assert_eq!(tiny, None);
    }
}
