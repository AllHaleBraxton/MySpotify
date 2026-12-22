//! Which numbers an axis shows, and which labels fit.

/// Labels are at least this far apart.
const GAP: f64 = 5.0;

/// Numbers that are easy to read, from at or below `min` to at or above `max`.
pub fn nice_ticks(min: f64, max: f64, count: u32) -> Vec<f64> {
    let count = count.max(2);
    if min == max {
        return ticks_around(min, count);
    }
    for correction in 0..1000 {
        let step = adaptive_step((max - min) / f64::from(count - 1), f64::from(correction));
        let middle = if min <= 0.0 && max >= 0.0 {
            0.0
        } else {
            let middle = f64::midpoint(min, max);
            middle - middle % step
        };
        let mut below = ceil((middle - min) / step);
        let mut above = ceil((max - middle) / step);
        let missing = f64::from(count) - (below + above + 1.0);
        if missing < 0.0 {
            // A greater step is needed.
            continue;
        }
        if max > 0.0 {
            above += missing;
        } else {
            below += missing;
        }
        return steps(middle - below * step, middle + (above + 0.1) * step, step);
    }
    vec![min, max]
}

/// Starts with `min` and ends with `max`, however odd these are.
pub fn exact_ticks(min: f64, max: f64, count: u32) -> Vec<f64> {
    if min == max {
        return vec![min];
    }
    let step = adaptive_step((max - min) / f64::from(count.max(2) - 1), 0.0);
    let mut ticks = steps(min, max, step);
    ticks.push(max);
    ticks
}

fn ticks_around(value: f64, count: u32) -> Vec<f64> {
    let half = (count - 1) / 2;
    let middle = if value == 0.0 {
        f64::from(half)
    } else {
        value.floor()
    };
    (0..count)
        .map(|index| middle + f64::from(index) - f64::from(half))
        .collect()
}

/// The next multiple of a twentieth of the order of magnitude.
fn adaptive_step(rough: f64, correction: f64) -> f64 {
    let digits = rough.log10().floor() + 1.0;
    let magnitude = 10_f64.powf(digits);
    let part = if digits == 1.0 { 0.1 } else { 0.05 };
    clean((ceil(rough / magnitude / part) + correction) * part * magnitude)
}

fn steps(from: f64, to: f64, step: f64) -> Vec<f64> {
    (0..1000)
        .map(|index| clean(from + f64::from(index) * step))
        .take_while(|value| *value < to)
        .collect()
}

/// Without the errors of binary fractions, which would add another step.
fn ceil(value: f64) -> f64 {
    (value - 1e-9).ceil().max(0.0)
}

fn clean(value: f64) -> f64 {
    (value * 1e9).round() / 1e9
}

/// Where the labels go that do not touch each other. The last one always has a
/// place, and moves if it would be cut off. Positions are ascending.
pub fn fitting_labels(
    positions: &[f64],
    size: impl Fn(usize) -> f64,
    limit: f64,
) -> Vec<(usize, f64)> {
    let mut end = limit;
    let mut shown = Vec::new();
    for (index, position) in positions.iter().copied().enumerate().rev() {
        if position > end && index + 1 < positions.len() {
            continue;
        }
        let half = size(index) / 2.0;
        let position = if index + 1 == positions.len() {
            position.min(end - half)
        } else {
            position
        };
        if position - half >= 0.0 && position + half <= end {
            end = position - half - GAP;
            shown.push((index, position));
        }
    }
    shown.reverse();
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    // The expected numbers come from the chart library of the original.
    #[test]
    fn ticks_are_nice() {
        assert_eq!(nice_ticks(0.0, 4.0, 5), [0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(nice_ticks(0.0, 36.6, 5), [0.0, 10.0, 20.0, 30.0, 40.0]);
        assert_eq!(nice_ticks(0.0, 100.0, 5), [0.0, 25.0, 50.0, 75.0, 100.0]);
        assert_eq!(nice_ticks(0.0, 2.2, 5), [0.0, 0.55, 1.1, 1.65, 2.2]);
        assert_eq!(nice_ticks(0.0, 0.13, 5), [0.0, 0.035, 0.07, 0.105, 0.14]);
        assert_eq!(
            nice_ticks(1990.5, 2015.7, 5),
            [1988.0, 1995.0, 2002.0, 2009.0, 2016.0]
        );
        assert_eq!(
            nice_ticks(0.0, 987.0, 5),
            [0.0, 250.0, 500.0, 750.0, 1000.0]
        );
        assert_eq!(nice_ticks(0.0, 0.0, 5), [0.0, 1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn exact_ticks_keep_the_ends() {
        assert_eq!(exact_ticks(0.0, 11.0, 5), [0.0, 3.0, 6.0, 9.0, 11.0]);
        assert_eq!(exact_ticks(0.0, 1.0, 5), [0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(exact_ticks(1990.5, 1990.5, 5), [1990.5]);
    }

    #[test]
    fn labels_do_not_touch() {
        let positions = [0.0, 30.0, 60.0, 90.0, 120.0];
        // The first is cut off on the left, the last moves to the left.
        assert_eq!(
            fitting_labels(&positions, |_| 20.0, 125.0),
            [(1, 30.0), (2, 60.0), (3, 90.0), (4, 115.0)]
        );
        assert_eq!(
            fitting_labels(&positions, |_| 40.0, 140.0),
            [(2, 60.0), (4, 120.0)]
        );
        assert!(fitting_labels(&[], |_| 40.0, 140.0).is_empty());
    }
}
