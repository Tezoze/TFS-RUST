//! Page layout and small formatting helpers. Server-rendered, no external assets.

use std::fmt::Write as _;

/// Escape text for an HTML text node or a double-quoted attribute.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// IPv4 packed like `players.lastip`: the first octet is the low byte.
pub fn format_ip(packed: u32) -> String {
    let [a, b, c, d] = packed.to_le_bytes();
    format!("{a}.{b}.{c}.{d}")
}

/// Parse dotted IPv4 into the `players.lastip` packing.
pub fn parse_ip(text: &str) -> Option<u32> {
    let mut bytes = [0u8; 4];
    let mut parts = text.trim().split('.');
    for slot in &mut bytes {
        *slot = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then(|| u32::from_le_bytes(bytes))
}

/// `3h 05m`, `12m 30s` or `45s`.
pub fn format_duration(secs: i64) -> String {
    let secs = secs.max(0);
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

/// `1,234,567`.
pub fn format_count(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `12.3 MB`.
pub fn format_bytes(n: i64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = n.max(0) as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// A time the browser rewrites into the viewer's own time zone (UTC text as fallback).
pub fn time_tag(unix: i64) -> String {
    format!(r#"<time data-ts="{unix}">{}</time>"#, utc_text(unix))
}

/// `2026-12-11 00:35 UTC` without a date library.
pub fn utc_text(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60
    )
}

/// One headline number.
pub fn stat_tile(label: &str, value: &str, note: &str) -> String {
    format!(
        r#"<div class="tile"><div class="tile-label">{}</div><div class="tile-value">{}</div><div class="tile-note">{}</div></div>"#,
        escape(label),
        escape(value),
        note
    )
}

/// A table from already-escaped cell HTML.
pub fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let mut out = String::from(r#"<div class="table-wrap"><table><thead><tr>"#);
    for h in headers {
        let _ = write!(out, "<th>{}</th>", escape(h));
    }
    out.push_str("</tr></thead><tbody>");
    if rows.is_empty() {
        let _ = write!(
            out,
            r#"<tr><td colspan="{}" class="empty">No data yet.</td></tr>"#,
            headers.len()
        );
    }
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            let _ = write!(out, "<td>{cell}</td>");
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div>");
    out
}

/// Links that switch a page's time range.
pub fn range_links(path: &str, current: &str, options: &[(&str, &str)]) -> String {
    let mut out = String::from(r#"<nav class="ranges">"#);
    for (key, label) in options {
        let class = if *key == current { "on" } else { "" };
        let _ = write!(
            out,
            r#"<a class="{class}" href="{path}?range={key}">{label}</a>"#
        );
    }
    out.push_str("</nav>");
    out
}

const NAV: [(&str, &str); 14] = [
    ("/", "Overview"),
    ("/population", "Population"),
    ("/world", "World"),
    ("/progress", "Progress"),
    ("/economy", "Economy"),
    ("/items", "Items"),
    ("/trades", "Trades"),
    ("/alerts", "Alerts"),
    ("/suspects", "Suspects"),
    ("/security", "Security"),
    ("/activity", "Client activity"),
    ("/gm", "GM log"),
    ("/health", "Server health"),
    ("/logins", "Logins"),
];

/// Wrap `body` in the shared page.
pub fn page(title: &str, active: &str, body: &str) -> String {
    let mut nav = String::new();
    for (href, label) in NAV {
        let class = if href == active { "on" } else { "" };
        let _ = write!(nav, r#"<a class="{class}" href="{href}">{label}</a>"#);
    }
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · TFS Rust</title>
<style>{CSS}</style></head>
<body class="viz-root"><header><strong>TFS Rust</strong><nav class="main">{nav}</nav></header>
<main><h1>{title}</h1>{body}</main>
<script>{JS}</script></body></html>"#,
        title = escape(title),
    )
}

const CSS: &str = r"
.viz-root{color-scheme:light;--surface-0:#f6f6f6;--surface-1:#fff;--text-primary:#191919;--text-secondary:#666;--grid:#e4e4e4;--series-1:#257de0;--series-2:#f47230;--serious:#c2410c}
@media (prefers-color-scheme:dark){.viz-root{color-scheme:dark;--surface-0:#101010;--surface-1:#191919;--text-primary:#efefef;--text-secondary:#9c9c9c;--grid:#333;--series-1:#338ced;--series-2:#e76624;--serious:#fb923c}}
*{box-sizing:border-box}
body{margin:0;font:15px/1.45 system-ui,sans-serif;background:var(--surface-0);color:var(--text-primary)}
header{display:flex;flex-wrap:wrap;gap:8px 20px;align-items:center;padding:10px 16px;background:var(--surface-1);border-bottom:1px solid var(--grid)}
nav a{color:var(--text-secondary);text-decoration:none;padding:4px 10px;border-radius:6px;display:inline-block}
nav a.on{color:var(--text-primary);background:var(--surface-0);font-weight:600}
main{max-width:1100px;margin:0 auto;padding:8px 16px 48px}
h1{font-size:22px;margin:16px 0 12px}
h2{font-size:16px;margin:0 0 2px}
.sub{color:var(--text-secondary);font-size:13px;margin:0 0 8px}
.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:12px;margin-bottom:16px}
.tile,.card{background:var(--surface-1);border:1px solid var(--grid);border-radius:10px;padding:12px 14px}
.card{margin-bottom:16px}
.tile-label,.tile-note{color:var(--text-secondary);font-size:13px}
.tile-value{font-size:26px;font-weight:650;font-variant-numeric:tabular-nums}
.warn{color:var(--serious);font-weight:600}
.table-wrap{overflow-x:auto}
table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}
th,td{text-align:left;padding:6px 10px;border-bottom:1px solid var(--grid);white-space:nowrap}
th{color:var(--text-secondary);font-weight:600;font-size:13px}
td.empty{color:var(--text-secondary)}
.ranges{margin:0 0 12px}
form.filter{display:flex;gap:8px;margin:0 0 12px}
form.filter input{flex:1;max-width:320px;padding:7px 10px;border:1px solid var(--grid);border-radius:6px;background:var(--surface-1);color:inherit;font:inherit}
form.filter button{padding:7px 14px;border:1px solid var(--grid);border-radius:6px;background:var(--surface-1);color:inherit;font:inherit}
.chart{position:relative}
.chart svg{display:block;width:100%;height:auto;touch-action:pan-y}
.chart .grid{stroke:var(--grid);stroke-width:1}
.chart .axis-text{fill:var(--text-secondary);font-size:17px}
.charts{display:grid;grid-template-columns:repeat(auto-fill,minmax(min(100%,460px),1fr));gap:0 16px}
main a{color:var(--series-1)}
.chart .line{fill:none;stroke-width:2;stroke-linejoin:round;stroke-linecap:round}
.chart .s1{stroke:var(--series-1)}.chart .s2{stroke:var(--series-2)}
.chart .cross{stroke:var(--text-secondary);stroke-width:1;visibility:hidden}
.chart .dot{stroke:var(--surface-1);stroke-width:2;visibility:hidden}
.chart .d1{fill:var(--series-1)}.chart .d2{fill:var(--series-2)}
.legend{display:flex;gap:14px;font-size:13px;color:var(--text-secondary);margin:2px 0 4px}
.legend i{display:inline-block;width:14px;height:3px;border-radius:2px;vertical-align:middle;margin-right:5px}
.legend .k1{background:var(--series-1)}.legend .k2{background:var(--series-2)}
.tip{position:absolute;top:4px;pointer-events:none;background:var(--surface-1);border:1px solid var(--grid);border-radius:6px;padding:5px 8px;font-size:12px;white-space:nowrap;visibility:hidden;font-variant-numeric:tabular-nums}
.tip i{display:inline-block;width:8px;height:8px;border-radius:50%;margin-right:5px}
ul.signals{margin:4px 0 0;padding-left:18px;font-size:14px}ul.signals li{margin:2px 0}
.suspect{padding:10px 0;border-top:1px solid var(--grid)}.suspect .who{display:flex;gap:8px;align-items:baseline;flex-wrap:wrap}.suspect .sub{margin:0}
.alert-text{margin:4px 0 0;font-size:14px}
.score{display:inline-block;min-width:2.2em;text-align:center;font-weight:700;border:1px solid var(--grid);border-radius:6px;padding:0 6px}
.heat{overflow-x:auto}.heat svg{max-width:100%;height:auto;border:1px solid var(--grid);border-radius:6px}
.ramp{display:inline-flex;vertical-align:middle;margin:0 4px}.ramp i{display:inline-block;width:14px;height:10px;background:var(--series-1)}.heat{--heat:#ff2e9a}.ramp.hot{background:#096}.ramp.hot i{background:var(--heat)}
details{margin-top:6px}summary{color:var(--text-secondary);font-size:13px;cursor:pointer}
.empty-chart{color:var(--text-secondary);padding:28px 0;text-align:center}
";

const JS: &str = r#"
const pad=n=>String(n).padStart(2,'0');
const fmt=(ts,short)=>{const d=new Date(ts*1000);const t=pad(d.getHours())+':'+pad(d.getMinutes());
 return short===1?t:short===2?pad(d.getDate())+'/'+pad(d.getMonth()+1):d.getFullYear()+'-'+pad(d.getMonth()+1)+'-'+pad(d.getDate())+' '+t;};
document.querySelectorAll('time[data-ts]').forEach(e=>{e.textContent=fmt(+e.dataset.ts,0)});
document.querySelectorAll('text[data-ts]').forEach(e=>{e.textContent=fmt(+e.dataset.ts,+e.dataset.short)});
document.querySelectorAll('.chart[data-chart]').forEach(box=>{
 const c=JSON.parse(box.dataset.chart),svg=box.querySelector('svg'),tip=box.querySelector('.tip'),
  cross=box.querySelector('.cross'),dots=box.querySelectorAll('.dot');
 if(!svg||!c.t.length)return;
 const x=i=>c.x0+(c.t[i]-c.t0)/(c.t1-c.t0||1)*c.w, y=v=>c.y0+c.h-(v/c.max)*c.h;
 const move=ev=>{const r=svg.getBoundingClientRect(),px=(ev.clientX-r.left)/r.width*c.vw;
  let best=0,bd=1e18;for(let i=0;i<c.t.length;i++){const d=Math.abs(x(i)-px);if(d<bd){bd=d;best=i}}
  const cx=x(best);cross.setAttribute('x1',cx);cross.setAttribute('x2',cx);cross.style.visibility='visible';
  let html='<div>'+fmt(c.t[best],0)+'</div>';
  c.s.forEach((s,k)=>{const v=s.v[best];dots[k].setAttribute('cx',cx);dots[k].setAttribute('cy',y(v));dots[k].style.visibility='visible';
   html+='<div><i style="background:var(--series-'+(k+1)+')"></i>'+s.n+': <b>'+v.toLocaleString()+'</b> '+c.unit+'</div>'});
  tip.innerHTML=html;tip.style.visibility='visible';
  const left=cx/c.vw*r.width;tip.style.left=(left>r.width/2?left-tip.offsetWidth-10:left+10)+'px';};
 const hide=()=>{cross.style.visibility='hidden';tip.style.visibility='hidden';dots.forEach(d=>d.style.visibility='hidden')};
 svg.addEventListener('pointermove',move);svg.addEventListener('pointerdown',move);svg.addEventListener('pointerleave',hide);
});
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_covers_the_five_html_characters() {
        assert_eq!(
            escape(r#"<a href="x">Tom & 'Jerry'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;Tom &amp; &#39;Jerry&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn ip_uses_the_lastip_packing_both_ways() {
        assert_eq!(format_ip(0x0100_007f), "127.0.0.1");
        assert_eq!(parse_ip("127.0.0.1"), Some(0x0100_007f));
        assert_eq!(parse_ip("10.0.0"), None);
        assert_eq!(parse_ip("1.2.3.4.5"), None);
        assert_eq!(parse_ip("Bubble"), None);
    }

    #[test]
    fn durations_counts_and_bytes_read_naturally() {
        assert_eq!(format_duration(45), "45s");
        assert_eq!(format_duration(750), "12m 30s");
        assert_eq!(format_duration(3 * 3600 + 5 * 60), "3h 05m");
        assert_eq!(format_count(1_234_567), "1,234,567");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn utc_text_matches_known_dates() {
        assert_eq!(utc_text(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc_text(1_796_949_916), "2026-12-11 00:45 UTC");
        assert_eq!(utc_text(951_782_400), "2000-02-29 00:00 UTC");
    }
}
