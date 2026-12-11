//! Server-drawn SVG line charts: one y-axis, one or two series, thin lines, a hover
//! crosshair with a tooltip (driven by the page script) and the same numbers as a table.

use std::fmt::Write as _;

use crate::html::{escape, table, time_tag};

const VIEW_W: f64 = 640.0;
const VIEW_H: f64 = 260.0;
const PLOT_X: f64 = 56.0;
const PLOT_Y: f64 = 10.0;
const PLOT_W: f64 = VIEW_W - PLOT_X - 10.0;
const PLOT_H: f64 = VIEW_H - PLOT_Y - 34.0;
/// Rows the "Data table" under a chart shows at most (newest first).
const TABLE_ROWS: usize = 200;

/// One line. All series of a chart share the chart's timestamps.
pub struct Series<'a> {
    pub name: &'a str,
    pub values: Vec<i64>,
}

pub struct LineChart<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub unit: &'a str,
    /// Unix seconds, ascending.
    pub times: &'a [i64],
    /// At most two; a third would need its own chart.
    pub series: Vec<Series<'a>>,
}

/// A round axis maximum at or above `max` (1, 2 or 5 times a power of ten).
pub fn nice_max(max: i64) -> i64 {
    if max <= 4 {
        return 4;
    }
    let mut step = 1_i64;
    loop {
        for mult in [1, 2, 5] {
            let candidate = step.saturating_mul(mult);
            if candidate >= max {
                return candidate;
            }
        }
        step = step.saturating_mul(10);
    }
}

fn short_number(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{}M", n / 1_000_000)
    } else if n >= 10_000 {
        format!("{}k", n / 1_000)
    } else {
        n.to_string()
    }
}

impl LineChart<'_> {
    pub fn render(&self) -> String {
        let mut out = format!(
            r#"<section class="card"><h2>{}</h2><p class="sub">{}</p>"#,
            escape(self.title),
            escape(self.subtitle)
        );
        if self.times.is_empty() {
            out.push_str(r#"<div class="empty-chart">No data in this range yet.</div></section>"#);
            return out;
        }
        if self.series.len() > 1 {
            out.push_str(r#"<div class="legend">"#);
            for (k, s) in self.series.iter().enumerate() {
                let _ = write!(
                    out,
                    r#"<span><i class="k{}"></i>{}</span>"#,
                    k + 1,
                    escape(s.name)
                );
            }
            out.push_str("</div>");
        }

        let t0 = self.times[0];
        let t1 = self.times[self.times.len() - 1];
        let span = (t1 - t0).max(1) as f64;
        let data_max = self
            .series
            .iter()
            .flat_map(|s| s.values.iter().copied())
            .max()
            .unwrap_or(0);
        let max = nice_max(data_max);
        let x = |t: i64| PLOT_X + (t - t0) as f64 / span * PLOT_W;
        let y = |v: i64| PLOT_Y + PLOT_H - (v.max(0) as f64 / max as f64) * PLOT_H;

        let _ = write!(
            out,
            r#"<div class="chart" data-chart="{}"><svg viewBox="0 0 {VIEW_W} {VIEW_H}" role="img" aria-label="{}">"#,
            escape(&self.hover_json(t0, t1, max)),
            escape(self.title)
        );
        for i in 0..=4 {
            let value = max * i / 4;
            let gy = y(value);
            let _ = write!(
                out,
                r#"<line class="grid" x1="{PLOT_X}" x2="{:.1}" y1="{gy:.1}" y2="{gy:.1}"/><text class="axis-text" x="{:.1}" y="{:.1}" text-anchor="end">{}</text>"#,
                PLOT_X + PLOT_W,
                PLOT_X - 8.0,
                gy + 6.0,
                short_number(value)
            );
        }
        // Clock times for ranges up to two days, dates beyond.
        let short = if t1 - t0 <= 2 * 86_400 { 1 } else { 2 };
        for i in 0..=4 {
            let t = t0 + (t1 - t0) * i / 4;
            let anchor = match i {
                0 => "start",
                4 => "end",
                _ => "middle",
            };
            let _ = write!(
                out,
                r#"<text class="axis-text" data-ts="{t}" data-short="{short}" x="{:.1}" y="{:.1}" text-anchor="{anchor}"></text>"#,
                x(t),
                VIEW_H - 8.0
            );
        }
        for (k, s) in self.series.iter().enumerate() {
            let mut path = String::new();
            for (i, (&t, &v)) in self.times.iter().zip(&s.values).enumerate() {
                let cmd = if i == 0 { 'M' } else { 'L' };
                let _ = write!(path, "{cmd}{:.1} {:.1}", x(t), y(v));
            }
            let _ = write!(out, r#"<path class="line s{}" d="{path}"/>"#, k + 1);
        }
        let _ = write!(
            out,
            r#"<line class="cross" y1="{PLOT_Y}" y2="{:.1}"/>"#,
            PLOT_Y + PLOT_H
        );
        for k in 0..self.series.len() {
            let _ = write!(out, r#"<circle class="dot d{}" r="4"/>"#, k + 1);
        }
        out.push_str(r#"</svg><div class="tip"></div></div>"#);
        out.push_str(&self.data_table());
        out.push_str("</section>");
        out
    }

    /// Geometry and values for the page script's crosshair and tooltip.
    fn hover_json(&self, t0: i64, t1: i64, max: i64) -> String {
        let join = |values: &[i64]| {
            values
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        let series = self
            .series
            .iter()
            .map(|s| {
                format!(
                    r#"{{"n":"{}","v":[{}]}}"#,
                    json_text(s.name),
                    join(&s.values)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"t":[{}],"s":[{series}],"t0":{t0},"t1":{t1},"max":{max},"unit":"{}","x0":{PLOT_X},"y0":{PLOT_Y},"w":{PLOT_W},"h":{PLOT_H},"vw":{VIEW_W}}}"#,
            join(self.times),
            json_text(self.unit)
        )
    }

    fn data_table(&self) -> String {
        let mut headers = vec!["Time"];
        headers.extend(self.series.iter().map(|s| s.name));
        let rows: Vec<Vec<String>> = self
            .times
            .iter()
            .enumerate()
            .rev()
            .take(TABLE_ROWS)
            .map(|(i, &t)| {
                let mut row = vec![time_tag(t)];
                row.extend(self.series.iter().map(|s| s.values[i].to_string()));
                row
            })
            .collect();
        format!(
            "<details><summary>Data table ({})</summary>{}</details>",
            escape(self.unit),
            table(&headers, &rows)
        )
    }
}

/// Text inside a JSON string. Names here are fixed labels, so this only has to be safe.
fn json_text(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .flat_map(|c| match c {
            '"' | '\\' => vec!['\\', c],
            _ => vec![c],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_max_rounds_up_to_one_two_or_five_times_a_power_of_ten() {
        assert_eq!(nice_max(0), 4);
        assert_eq!(nice_max(4), 4);
        assert_eq!(nice_max(5), 5);
        assert_eq!(nice_max(7), 10);
        assert_eq!(nice_max(18), 20);
        assert_eq!(nice_max(260), 500);
        assert_eq!(nice_max(1000), 1000);
    }

    #[test]
    fn an_empty_chart_says_so_instead_of_drawing_axes() {
        let chart = LineChart {
            title: "Players online",
            subtitle: "",
            unit: "players",
            times: &[],
            series: vec![Series {
                name: "Players",
                values: vec![],
            }],
        };
        let html = chart.render();
        assert!(html.contains("No data in this range yet."));
        assert!(!html.contains("<svg"));
    }

    #[test]
    fn a_chart_draws_one_path_per_series_and_a_legend_only_for_two() {
        let times = [100, 200, 300];
        let one = LineChart {
            title: "A",
            subtitle: "",
            unit: "ms",
            times: &times,
            series: vec![Series {
                name: "p99",
                values: vec![1, 5, 3],
            }],
        };
        let html = one.render();
        assert_eq!(html.matches("<path").count(), 1);
        assert!(!html.contains("class=\"legend\""));
        assert!(html.contains("M56.0 "));

        let two = LineChart {
            title: "B <x>",
            subtitle: "",
            unit: "ms",
            times: &times,
            series: vec![
                Series {
                    name: "p99",
                    values: vec![1, 5, 3],
                },
                Series {
                    name: "worst",
                    values: vec![2, 9, 4],
                },
            ],
        };
        let html = two.render();
        assert_eq!(html.matches("<path").count(), 2);
        assert!(html.contains("class=\"legend\""));
        assert!(html.contains("B &lt;x&gt;"));
        assert!(html.contains("&quot;max&quot;:10"));
    }
}
