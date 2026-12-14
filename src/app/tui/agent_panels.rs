//! Agent panels (`a`): a box per tool, Codex and Claude Code, between the metric boxes and the
//! process list. With room, tiles in big digits, readable from afar: agents running, each plan
//! limit with a gauge, today's tokens. Without, lines of text: the limits, the tokens and a row
//! per agent.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

use super::boxes::{Titles, draw_box};
use super::proc_view::{cut_end, cut_start};
use super::theme::{self, busy, dim, gradient, heading, text};
use super::widgets::{Gauge, Graph};
use crate::agents::{Agent, Report, clock, count, duration};

/// Rows of the big view inside the borders: a label, three rows of digits and a gauge.
pub(super) const BIG_ROWS: u16 = 5;

/// Glyphs of 3x5 pixels, a byte per pixel row with the left pixel in bit 2, drawn in half
/// blocks: 3 cells wide and 3 rows tall.
#[rustfmt::skip]
const GLYPHS: &[(char, [u8; 5])] = &[
  ('0', [7, 5, 5, 5, 7]), ('1', [2, 6, 2, 2, 7]), ('2', [7, 1, 7, 4, 7]), ('3', [7, 1, 3, 1, 7]),
  ('4', [5, 5, 7, 1, 1]), ('5', [7, 4, 7, 1, 7]), ('6', [7, 4, 7, 5, 7]), ('7', [7, 1, 1, 1, 1]),
  ('8', [7, 5, 7, 5, 7]), ('9', [7, 5, 7, 1, 7]), ('%', [5, 1, 2, 4, 5]), ('/', [1, 1, 2, 4, 4]),
  ('-', [0, 0, 7, 0, 0]), ('.', [0, 0, 0, 0, 2]), ('k', [4, 5, 6, 5, 5]), ('M', [5, 7, 5, 5, 5]),
  ('B', [6, 5, 6, 5, 6]), ('?', [7, 1, 2, 0, 2]),
];

/// Pixel columns of a glyph, by their bit: a dot takes one cell, the others three.
fn columns(c: char) -> &'static [u8] {
  if c == '.' { &[2] } else { &[4, 2, 1] }
}

/// `text` in big digits: three rows of half blocks, a blank cell between the glyphs.
pub(super) fn big(text: &str) -> [String; 3] {
  let mut rows: [String; 3] = Default::default();
  for (i, c) in text.chars().enumerate() {
    let glyph = GLYPHS.iter().find(|(g, _)| *g == c).map_or([0; 5], |&(_, pixels)| pixels);
    for (r, row) in rows.iter_mut().enumerate() {
      if i > 0 {
        row.push(' ');
      }
      let (top, bottom) = (glyph[r * 2], glyph.get(r * 2 + 1).copied().unwrap_or(0));
      for &bit in columns(c) {
        row.push(match (top & bit != 0, bottom & bit != 0) {
          (true, true) => '█',
          (true, false) => '▀',
          (false, true) => '▄',
          (false, false) => ' ',
        });
      }
    }
  }
  rows
}

/// Cells of `text` in big digits.
pub(super) fn big_width(text: &str) -> usize {
  text.chars().map(|c| columns(c).len() + 1).sum::<usize>().saturating_sub(1)
}

/// `text` in small digits: the glyphs in sextants (2x3 pixels a cell), a blank pixel column after
/// each, centered in three rows of nine pixel rows; two cells a digit.
pub(super) fn small(text: &str) -> [String; 3] {
  // pixel columns, bit `y` for pixel row `y` from the top: the glyph in rows 2 to 6
  let mut cols: Vec<u16> = vec![];
  for c in text.chars() {
    let glyph = GLYPHS.iter().find(|(g, _)| *g == c).map_or([0; 5], |&(_, pixels)| pixels);
    for &bit in columns(c) {
      cols.push((0..5).filter(|&y| glyph[y] & bit != 0).map(|y| 1 << (y + 2)).sum());
    }
    cols.push(0);
  }
  if cols.len() % 2 == 1 {
    cols.push(0);
  }

  let mut rows: [String; 3] = Default::default();
  for (r, row) in rows.iter_mut().enumerate() {
    for pair in cols.chunks(2) {
      let pixels = (0..3).fold(0, |cell, dy| {
        let y = r * 3 + dy;
        cell | u32::from(pair[0] >> y & 1) << (dy * 2) | u32::from(pair[1] >> y & 1) << (dy * 2 + 1)
      });
      row.push(sextant(pixels));
    }
  }
  rows
}

/// Cells of `text` in small digits.
pub(super) fn small_width(text: &str) -> usize {
  text.chars().map(|c| columns(c).len() + 1).sum::<usize>().div_ceil(2)
}

/// The sextant of `pixels`, bit 0 the top left and bit 1 the top right pixel, bits 2 and 3 the
/// middle row, 4 and 5 the bottom one: U+1FB00 on, which leaves out the blank, the half blocks
/// and the full block.
fn sextant(pixels: u32) -> char {
  match pixels {
    0 => ' ',
    21 => '▌',
    42 => '▐',
    63 => '█',
    _ => {
      let skipped = u32::from(pixels > 21) + u32::from(pixels > 42);
      char::from_u32(0x1FB00 + pixels - 1 - skipped).unwrap_or('?')
    }
  }
}

/// `n` in at most three digits and a unit: `227M`, `9.8k`.
fn short(n: u64) -> String {
  let units = [(1e9, "B"), (1e6, "M"), (1e3, "k"), (1.0, "")];
  let (scale, unit) = units.into_iter().find(|&(scale, _)| n as f64 >= scale).unwrap_or(units[3]);
  let value = n as f64 / scale;
  if value < 9.95 && !unit.is_empty() {
    format!("{value:.1}{unit}")
  } else {
    format!("{value:.0}{unit}")
  }
}

/// A tile of the big view: a label over a value in big digits over a gauge or a line.
pub(super) struct Tile {
  pub(super) label: String,
  pub(super) value: String,
  pub(super) color: Color,
  pub(super) under: Under,
}

pub(super) enum Under {
  Gauge(f64),
  /// History of newest-first samples: up to `Some(max)` in the load colors, or scaled to its peak
  /// (at least `floor`) in one color.
  Graph {
    data: Vec<u64>,
    max: Option<u64>,
    floor: u64,
  },
  /// A dot per agent, the running ones first.
  Agents(usize, usize),
  Text(String),
}

/// The tiles of `report`: `?` for numbers of a helper that stopped.
fn tiles(report: &Report, now: i64) -> Vec<Tile> {
  let unknown = |label: String, under| Tile { label, value: "?".into(), color: theme::DIM, under };
  let (running, all) = (report.running(), report.agents.len());
  let mut tiles = vec![if report.stale {
    unknown("agents running".into(), Under::Text(String::new()))
  } else {
    let color = if running > 0 { theme::BUSY } else { theme::TEXT };
    let (value, under) = (format!("{running}/{all}"), Under::Agents(running, all));
    Tile { label: "agents running".into(), value, color, under }
  }];
  for limit in &report.limits {
    if report.stale {
      tiles.push(unknown(limit.label(), Under::Gauge(0.0)));
      continue;
    }
    let used = f64::from(limit.used_at(now)) / 100.0;
    // `week Thu 09:59`: 14 cells, the width of a tile of seven in 120 columns
    let label = format!("{} {}", limit.label(), clock(limit.resets_at, now));
    let (value, color) = (format!("{:.0}%", used * 100.0), theme::pace(limit.pace_at(now)));
    tiles.push(Tile { label, value, color, under: Under::Gauge(used) });
  }
  // Claude's usage comes from `macmon agents`: unknown while it doesn't run or can't check
  if report.limits.is_empty() && report.tool == "Claude" {
    for window in ["5h", "week"] {
      tiles.push(unknown(format!("{window} · no data"), Under::Gauge(0.0)));
    }
  }
  tiles.push(if report.stale {
    unknown("tokens today".into(), Under::Text(String::new()))
  } else {
    let out = Under::Text(format!("{} out", count(report.tokens.output)));
    let value = short(report.tokens.total);
    Tile { label: "tokens today".into(), value, color: theme::TEXT, under: out }
  });
  tiles
}

/// Tiles of the big view of `report`, for its share of the width.
pub(super) fn tile_count(report: &Report) -> u16 {
  tiles(report, 0).len() as u16
}

/// Areas of `count` tiles side by side in `area`, each with a blank cell on both sides.
pub(super) fn tile_areas(area: Rect, count: usize) -> Vec<Rect> {
  let count = count.max(1) as u32;
  let edge = |i: u32| area.x + (u32::from(area.width) * i / count) as u16;
  let areas = (0..count).map(|i| (edge(i) + 1, edge(i + 1).saturating_sub(1)));
  areas
    .map(|(x, right)| Rect { x, width: right.saturating_sub(x), height: BIG_ROWS, ..area })
    .collect()
}

/// Draws `tile` in `area`: its label, its value in big digits and the line under them.
pub(super) fn render_tile(buf: &mut Buffer, area: Rect, tile: &Tile) {
  let Rect { x, width, .. } = area;
  buf.set_stringn(
    x,
    area.y,
    cut_end(&tile.label, width.into()),
    width.into(),
    Style::new().fg(theme::DIM),
  );
  for (row, line) in (area.y + 1..).zip(big(&tile.value)) {
    buf.set_stringn(x, row, line, width.into(), Style::new().fg(tile.color));
  }
  let under = Rect { x, y: area.y + 4, width, height: 1 };
  match &tile.under {
    Under::Gauge(ratio) => {
      // full blocks for the unused part, so its end shows from a distance
      let track = "█".repeat(width.into());
      buf.set_stringn(x, under.y, track, width.into(), Style::new().fg(theme::DIM));
      Gauge::new(*ratio, Some(tile.color)).render(under, buf);
    }
    Under::Graph { data, max, floor } => {
      let graph = Graph::new(data).floor(*floor);
      let graph = match max {
        Some(max) => graph.max(*max),
        None => graph.color(gradient(0.0)),
      };
      graph.render(under, buf);
    }
    Under::Agents(running, all) => {
      let dots = (0..*all).map(|i| if i < *running { busy("● ") } else { dim("○ ") });
      buf.set_line(x, under.y, &Line::from(dots.collect::<Vec<_>>()), width);
    }
    Under::Text(line) => {
      buf.set_stringn(x, under.y, line, width.into(), Style::new().fg(theme::DIM));
    }
  }
}

/// Most agent rows in a panel; with more agents, the last row counts the rest.
const MAX_ROWS: usize = 6;
/// Cells of a limit gauge.
const GAUGE_CELLS: usize = 10;
/// Snapshots of the limits older than this show their age.
const FRESH_SECS: i64 = 60;

/// Rows of the panel of `report`, borders included: the big view.
pub(super) fn height(_report: &Report) -> u16 {
  BIG_ROWS + 2
}

/// Rows of the text view of `report`, borders included.
#[cfg(test)]
fn text_height(report: &Report) -> u16 {
  let summary = 1 + usize::from(!report.limits.is_empty());
  super::boxes::cells(summary + report.agents.len().clamp(1, MAX_ROWS) + 2)
}

pub(super) fn render(f: &mut Frame, area: Rect, report: &Report, now: i64) {
  let mut title = vec![heading(report.tool)];
  if let Some(plan) = &report.plan {
    title.extend([dim(" · "), text(plan.clone())]);
  }
  let running = report.running();
  let mut counts = vec![text(running.to_string()), dim(" running · ")];
  counts.extend([text((report.agents.len() - running).to_string()), dim(" idle")]);
  if report.subagents > 0 {
    counts.extend([dim(" · "), text(report.subagents.to_string()), dim(" subagents")]);
  }
  if report.stale {
    counts = vec![dim("helper not running")];
  }
  let inner = draw_box(f, area, Titles::new(title).right(counts));

  // the tokens go first when the digits don't fit
  let mut tiles = tiles(report, now);
  let fits = |tiles: &[Tile]| {
    let mut areas = tiles.iter().zip(tile_areas(inner, tiles.len()));
    areas.all(|(tile, area)| big_width(&tile.value) <= usize::from(area.width) && area.width >= 10)
  };
  if !fits(&tiles) {
    tiles.pop();
  }
  if inner.height >= BIG_ROWS && fits(&tiles) {
    for (tile, area) in tiles.iter().zip(tile_areas(inner, tiles.len())) {
      render_tile(f.buffer_mut(), area, tile);
    }
    return;
  }

  // a blank cell on both sides, as in the process list
  let row = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), height: 1, ..inner };
  let lines = lines(report, now, usize::from(row.width));
  for (y, line) in (inner.top()..inner.bottom()).zip(lines) {
    f.buffer_mut().set_line(row.x, y, &line, row.width);
  }
}

/// The lines inside a panel `width` cells wide: limits, tokens, then the agents.
fn lines(report: &Report, now: i64, width: usize) -> Vec<Line<'static>> {
  if report.stale {
    return vec![dim("helper not running · start it with `macmon agents`").into()];
  }
  let mut lines = vec![];
  if !report.limits.is_empty() {
    lines.push(limits(report, now));
  }
  let tokens = report.tokens;
  let (total, output) = (count(tokens.total), count(tokens.output));
  let tokens = vec![dim("today "), text(total), dim(" tokens · "), text(output), dim(" out")];
  lines.push(Line::from(tokens));

  let shown = if report.agents.len() > MAX_ROWS { MAX_ROWS - 1 } else { MAX_ROWS };
  lines.extend(report.agents.iter().take(shown).map(|agent| agent_row(agent, now, width)));
  match report.agents.len() {
    0 => lines.push(dim("no agents").into()),
    n if n > shown => lines.push(dim(format!("+{} more", n - shown)).into()),
    _ => {}
  }
  lines
}

/// `week ████░░░░░░ 34% · resets Thu 09:59` per limit, the age of the snapshot, the credits.
fn limits(report: &Report, now: i64) -> Line<'static> {
  let mut spans = vec![];
  for limit in &report.limits {
    let used = f64::from(limit.used_at(now)) / 100.0;
    let filled = ((used * GAUGE_CELLS as f64).round() as usize).min(GAUGE_CELLS);
    if !spans.is_empty() {
      spans.push(dim("   "));
    }
    spans.push(dim(format!("{} ", limit.label())));
    spans.push(Span::styled("█".repeat(filled), theme::pace(limit.pace_at(now))));
    spans.push(dim("░".repeat(GAUGE_CELLS - filled)));
    spans.extend([text(format!(" {:.0}%", used * 100.0)), dim(" · resets ")]);
    spans.push(text(clock(limit.resets_at, now)));
  }
  if let Some(age) = report.limits_at.map(|at| now - at).filter(|&age| age > FRESH_SECS) {
    spans.push(dim(format!(" · {} ago", duration(age))));
  }
  if let Some(credits) = report.credits {
    spans.extend([dim(" · "), text(count(credits as u64)), dim(" credits")]);
  }
  Line::from(spans)
}

/// `● 2h10m  name  ~/dir`: running or idle and since when, the name, then the directory, cut
/// from the left, as far as it fits.
fn agent_row(agent: &Agent, now: i64, width: usize) -> Line<'static> {
  let mark = if agent.running { busy("●") } else { dim("○") };
  let since = format!(" {:>6}  ", duration(now - agent.since));
  let room = width.saturating_sub(10);
  let name = cut_end(&agent.name, room * 2 / 3);
  let mut spans = vec![mark, dim(since), text(name.clone())];

  let home = std::env::var("HOME").unwrap_or_default();
  let cwd = match agent.cwd.strip_prefix(&home) {
    Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
      format!("~{rest}")
    }
    _ => agent.cwd.clone(),
  };
  let left = room.saturating_sub(Span::raw(name).width() + 2);
  if left >= 6 && !cwd.is_empty() {
    spans.extend([dim("  "), dim(cut_start(&cwd, left))]);
  }
  Line::from(spans)
}

#[cfg(test)]
mod tests {
  use super::{big, big_width, lines, short, text_height as height};
  use crate::agents::{Agent, Limit, Report, Tokens};

  fn agent(name: &str, running: bool, since: i64) -> Agent {
    Agent { name: name.into(), cwd: "/work/macmon".into(), running, since }
  }

  fn text(report: &Report, width: usize) -> Vec<String> {
    let lines = lines(report, 10_000, width);
    lines.iter().map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect()).collect()
  }

  #[test]
  fn panels_show_limits_tokens_and_agents() {
    let mut report = Report {
      tool: "Codex",
      agents: vec![agent("Fix the build", true, 9_700), agent("Review", false, 2_800)],
      tokens: Tokens { total: 11_586_798, output: 14_483 },
      limits: vec![Limit { window_min: 10080, used_pct: 34.0, resets_at: 20_000 }],
      limits_at: Some(9_000),
      credits: Some(62_500.0),
      ..Report::default()
    };
    let rows = text(&report, 80);
    // the reset in local time, within a day: `HH:MM`
    let (start, end) = ("week ███░░░░░░░ 34% · resets ", " · 16m ago · 62.5k credits");
    assert!(rows[0].starts_with(start) && rows[0].ends_with(end), "{}", rows[0]);
    assert_eq!(rows[0].len(), start.len() + 5 + end.len());
    assert_eq!(rows[1], "today 11.6M tokens · 14.5k out");
    assert_eq!(rows[2], "●     5m  Fix the build  /work/macmon");
    assert_eq!(rows[3], "○  2h00m  Review  /work/macmon");
    assert_eq!(height(&report), 6);

    // a narrow panel keeps the name and drops the directory; seven agents: five and a count
    assert_eq!(text(&report, 24)[2], "●     5m  Fix the …");
    report.agents = (0..7).map(|i| agent("a", false, i)).collect();
    report.limits.clear();
    let rows = text(&report, 80);
    assert_eq!((rows.len(), rows[6].as_str()), (7, "+2 more"));
    assert_eq!(height(&report), 9);

    // none: one row says so
    report.agents.clear();
    assert_eq!(text(&report, 80)[1], "no agents");
  }

  #[test]
  fn a_tile_takes_the_width_it_gets() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    // Claude on the wall: 4 tiles in 69 columns, of 14 and 15 cells; `295M` takes 15
    let report = Report {
      tool: "Claude",
      agents: vec![agent("Fix the build", true, 9_700)],
      tokens: Tokens { total: 295_000_000, output: 1_200_000 },
      limits: [300, 10080]
        .map(|window_min| Limit { window_min, used_pct: 74.0, resets_at: 20_000 })
        .to_vec(),
      limits_at: Some(9_000),
      ..Report::default()
    };
    let mut term = Terminal::new(TestBackend::new(69, 7)).unwrap();
    term.draw(|f| super::render(f, f.area(), &report, 10_000)).unwrap();
    let buf = term.backend().buffer();
    let labels: String = (0..69).map(|x| buf[(x, 1)].symbol()).collect();
    assert!(labels.contains(" week ") && labels.contains(" tokens today "), "{labels}");
    assert_eq!(big_width("295M"), 15);
  }

  #[test]
  fn a_stopped_helper_shows_question_marks() {
    let report = Report { tool: "Claude", stale: true, ..Report::default() };
    let tiles = super::tiles(&report, 0);
    let tiles: Vec<_> =
      tiles.iter().map(|tile| (tile.label.as_str(), tile.value.as_str())).collect();
    let windows = [("5h · no data", "?"), ("week · no data", "?")];
    assert_eq!(
      tiles,
      [[("agents running", "?")].as_slice(), &windows, &[("tokens today", "?")]].concat()
    );
    assert_eq!(text(&report, 80), ["helper not running · start it with `macmon agents`"]);
  }

  #[test]
  fn big_digits_are_three_rows_of_half_blocks() {
    assert_eq!(
      [short(999), short(9_840), short(11_586_798), short(227e6 as u64)],
      ["999", "9.8k", "12M", "227M"]
    );
    assert_eq!(big("1/3"), ["▄█    █ ▀▀█", " █  ▄▀   ▀█", "▀▀▀ ▀   ▀▀▀"].map(String::from));
    // a dot takes one cell
    assert_eq!(big("1.7"), ["▄█    ▀▀█", " █      █", "▀▀▀ ▀   ▀"].map(String::from));
    assert_eq!([big_width("1/3"), big_width("0.12")], [11, 13]);
  }
}
