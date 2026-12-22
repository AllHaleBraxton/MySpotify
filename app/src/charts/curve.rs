//! Smooth lines through points that never go beyond them ("monotone cubic").

use std::fmt::Write;

type Point = (f64, f64);

/// Path data. Goes on from another path if `start` is `'L'`.
pub fn curve(points: &[Point], start: char) -> String {
    let mut path = String::new();
    let Some((x, y)) = points.first() else {
        return path;
    };
    // Writing to a string cannot fail.
    let _ = write!(path, "{start}{x:.3},{y:.3}");
    if let [_, (x, y)] = points {
        let _ = write!(path, "L{x:.3},{y:.3}");
        return path;
    }
    for (index, ends) in points.windows(2).enumerate() {
        let [(x0, y0), (x1, y1)] = ends else {
            continue;
        };
        let third = (x1 - x0) / 3.0;
        let slopes = (slope(points, index), slope(points, index + 1));
        let _ = write!(
            path,
            "C{:.3},{:.3},{:.3},{:.3},{x1:.3},{y1:.3}",
            x0 + third,
            y0 + third * slopes.0,
            x1 - third,
            y1 - third * slopes.1,
        );
    }
    path
}

fn slope(points: &[Point], index: usize) -> f64 {
    if index == 0 {
        return outer_slope(points.first(), points.get(1), || slope(points, 1));
    }
    if index + 1 >= points.len() {
        let before = index.saturating_sub(1);
        return outer_slope(points.get(before), points.get(index), || {
            slope(points, before)
        });
    }
    let [(x0, y0), (x1, y1), (x2, y2)] = [points[index - 1], points[index], points[index + 1]];
    let (left, right) = (x1 - x0, x2 - x1);
    let slopes = ((y1 - y0) / left, (y2 - y1) / right);
    if slopes.0 * slopes.1 <= 0.0 || !slopes.0.is_finite() || !slopes.1.is_finite() {
        return 0.0;
    }
    let mean = (slopes.0 * right + slopes.1 * left) / (left + right);
    let steepest = slopes.0.abs().min(slopes.1.abs()).min(mean.abs() / 2.0);
    2.0 * steepest * slopes.0.signum()
}

fn outer_slope(from: Option<&Point>, to: Option<&Point>, inner: impl Fn() -> f64) -> f64 {
    let (Some((x0, y0)), Some((x1, y1))) = (from, to) else {
        return 0.0;
    };
    if x1 == x0 {
        return 0.0;
    }
    (3.0 * (y1 - y0) / (x1 - x0) - inner()) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_the_same_curve_as_the_original() {
        let points = [(65.0, 209.0), (95.467, 168.2), (125.933, 209.0)];
        assert_eq!(
            curve(&points, 'M'),
            "M65.000,209.000C75.156,188.600,85.311,168.200,95.467,168.200\
             C105.622,168.200,115.778,188.600,125.933,209.000"
        );
        let points = [
            (0.0, 10.0),
            (10.0, 4.0),
            (25.0, 3.0),
            (30.0, 3.0),
            (50.0, 20.0),
        ];
        assert_eq!(
            curve(&points, 'M'),
            "M0.000,10.000C3.333,7.222,6.667,4.444,10.000,4.000\
             C15.000,3.333,20.000,3.000,25.000,3.000C26.667,3.000,28.333,3.000,30.000,3.000\
             C36.667,3.000,43.333,11.500,50.000,20.000"
        );
    }

    #[test]
    fn short_lines() {
        assert_eq!(curve(&[], 'M'), "");
        assert_eq!(curve(&[(1.0, 2.0)], 'M'), "M1.000,2.000");
        assert_eq!(
            curve(&[(1.0, 2.0), (3.0, 4.0)], 'L'),
            "L1.000,2.000L3.000,4.000"
        );
    }
}
