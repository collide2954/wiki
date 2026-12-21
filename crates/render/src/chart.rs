//! The overview of a page history (D610): the size of the page through
//! time, with the largest changes marked. One series, so no legend. The
//! list of revisions under the chart is its table view.

use crate::{Html, escape_into};
use std::fmt::Write as _;

/// One revision in the chart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    /// Seconds since 1970, in UTC.
    pub time: i64,
    /// The size of the text in bytes.
    pub size: i64,
    /// The text of the tooltip of a marked change.
    pub label: String,
}

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 140.0;
const LEFT: f64 = 8.0;
const RIGHT: f64 = 632.0;
const TOP: f64 = 22.0;
const BOTTOM: f64 = 112.0;
/// The number of changes that get a marker.
const MARKED: usize = 3;

/// The chart of `points`, which are in the order of time. `None` when there
/// is nothing to draw.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "sizes and times are far below 2^52, the limit of exact f64 integers"
)]
pub fn history_chart(points: &[Point], first: &str, last: &str) -> Option<Html> {
    let (start, end) = (points.first()?.time, points.last()?.time);
    let max = points.iter().map(|p| p.size).max()?.max(1);
    let span = end - start;
    let x = |k: usize, p: &Point| {
        if span > 0 {
            LEFT + (RIGHT - LEFT) * (p.time - start) as f64 / span as f64
        } else if points.len() > 1 {
            LEFT + (RIGHT - LEFT) * k as f64 / (points.len() - 1) as f64
        } else {
            RIGHT
        }
    };
    let y = |size: i64| BOTTOM - (BOTTOM - TOP) * size as f64 / max as f64;

    let mut out = String::new();
    let _ = write!(
        out,
        "<svg class=\"chart\" viewBox=\"0 0 {WIDTH} {HEIGHT}\" role=\"img\" aria-labelledby=\"chart-title\">\
         <title id=\"chart-title\">Size of the page through time: {} revisions, largest size {}</title>",
        points.len(),
        size_text(max)
    );
    let _ = write!(
        out,
        "<line class=\"axis\" x1=\"{LEFT}\" y1=\"{BOTTOM}\" x2=\"{RIGHT}\" y2=\"{BOTTOM}\"/>"
    );
    // The size holds from one save to the next, so the line steps.
    out.push_str("<path class=\"series\" d=\"");
    let mut prev_y = None;
    for (k, p) in points.iter().enumerate() {
        let (px, py) = (x(k, p), y(p.size));
        match prev_y {
            None => {
                let _ = write!(out, "M{px:.1},{py:.1}");
            }
            Some(old) => {
                let _ = write!(out, " L{px:.1},{old:.1} L{px:.1},{py:.1}");
            }
        }
        prev_y = Some(py);
    }
    if let (Some(py), true) = (prev_y, points.len() == 1) {
        let _ = write!(out, " L{LEFT},{py:.1}");
    }
    out.push_str("\"/>");

    // The largest changes, by the size of the change.
    let mut deltas: Vec<(i64, usize)> = points
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let before = if k == 0 { 0 } else { points[k - 1].size };
            ((p.size - before).abs(), k)
        })
        .filter(|(d, _)| *d > 0)
        .collect();
    deltas.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for &(_, k) in deltas.iter().take(MARKED) {
        let p = &points[k];
        let _ = write!(
            out,
            "<circle class=\"mark\" cx=\"{:.1}\" cy=\"{:.1}\" r=\"4\"><title>",
            x(k, p),
            y(p.size)
        );
        escape_into(&p.label, &mut out);
        out.push_str("</title></circle>");
    }
    let _ = write!(
        out,
        "<text class=\"tick\" x=\"{LEFT}\" y=\"14\">{}</text>",
        size_text(max)
    );
    let _ = write!(out, "<text class=\"tick\" x=\"{LEFT}\" y=\"130\">");
    escape_into(first, &mut out);
    let _ = write!(
        out,
        "</text><text class=\"tick\" x=\"{RIGHT}\" y=\"130\" text-anchor=\"end\">"
    );
    escape_into(last, &mut out);
    out.push_str("</text></svg>");
    Some(Html(out))
}

/// A size in bytes as short text.
#[must_use]
#[expect(clippy::cast_precision_loss, reason = "a page is far below 2^52 bytes")]
pub fn size_text(bytes: i64) -> String {
    if bytes.abs() < 1000 {
        format!("{bytes} bytes")
    } else {
        format!("{:.1} KB", bytes as f64 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Point, history_chart, size_text};

    fn point(time: i64, size: i64) -> Point {
        Point {
            time,
            size,
            label: format!("<{size}>"),
        }
    }

    #[test]
    fn the_chart_steps_and_marks_the_largest_changes() {
        let points = [
            point(0, 100),
            point(10, 400),
            point(20, 390),
            point(40, 1000),
            point(50, 0),
        ];
        let html = history_chart(&points, "start", "end")
            .map_or_else(String::new, |h| h.as_str().to_owned());
        assert!(
            html.starts_with("<svg class=\"chart\" viewBox=\"0 0 640 140\" role=\"img\""),
            "{html}"
        );
        assert!(html.contains("5 revisions, largest size 1.0 KB"), "{html}");
        assert!(
            html.contains(
                "d=\"M8.0,103.0 L132.8,103.0 L132.8,76.0 L257.6,76.0 L257.6,76.9 \
                 L507.2,76.9 L507.2,22.0 L632.0,22.0 L632.0,112.0\""
            ),
            "{html}"
        );
        let marks: Vec<&str> = html
            .split("<circle")
            .skip(1)
            .filter_map(|c| c.split("<title>").nth(1)?.split("</title>").next())
            .collect();
        assert_eq!(marks, ["&lt;0&gt;", "&lt;1000&gt;", "&lt;400&gt;"]);
        assert!(html.contains("cx=\"632.0\" cy=\"112.0\" r=\"4\""), "{html}");
        assert!(
            html.contains(">start</text>") && html.contains(">end</text>"),
            "{html}"
        );
    }

    #[test]
    fn edge_cases_draw_or_return_nothing() {
        assert_eq!(history_chart(&[], "a", "b"), None);
        let one = history_chart(&[point(5, 0)], "a", "a")
            .map_or_else(String::new, |h| h.as_str().to_owned());
        assert!(one.contains("M632.0,112.0 L8,112.0"), "{one}");
        assert!(!one.contains("<circle"), "{one}");
        let same_time = history_chart(&[point(5, 10), point(5, 20), point(5, 30)], "a", "a")
            .map_or_else(String::new, |h| h.as_str().to_owned());
        assert!(
            same_time.contains("M8.0,82.0 L320.0,82.0 L320.0,52.0 L632.0,52.0 L632.0,22.0"),
            "{same_time}"
        );
    }

    #[test]
    fn sizes_read_as_bytes_or_kilobytes() {
        assert_eq!(size_text(999), "999 bytes");
        assert_eq!(size_text(-12), "-12 bytes");
        assert_eq!(size_text(1000), "1.0 KB");
        assert_eq!(size_text(-2549), "-2.5 KB");
    }
}
