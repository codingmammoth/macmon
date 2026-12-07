//! Agent panels (`a`): a box per tool, Codex and Claude Code, between the metric boxes and the
//! process list: the plan limits, today's tokens and a row per agent.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::boxes::{Titles, cells, draw_box};
use super::proc_view::{cut_end, cut_start};
use super::theme::{busy, dim, gradient, heading, text};
use crate::agents::{Agent, Report, clock, count, duration};

/// Most agent rows in a panel; with more agents, the last row counts the rest.
const MAX_ROWS: usize = 6;
/// Cells of a limit gauge.
const GAUGE_CELLS: usize = 10;
/// Snapshots of the limits older than this show their age.
const FRESH_SECS: i64 = 60;

/// Rows of the panel of `report`, borders included.
pub(super) fn height(report: &Report) -> u16 {
  let summary = 1 + usize::from(!report.limits.is_empty());
  cells(summary + report.agents.len().clamp(1, MAX_ROWS) + 2)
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
  let inner = draw_box(f, area, Titles::new(title).right(counts));

  // a blank cell on both sides, as in the process list
  let row = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), height: 1, ..inner };
  let lines = lines(report, now, usize::from(row.width));
  for (y, line) in (inner.top()..inner.bottom()).zip(lines) {
    f.buffer_mut().set_line(row.x, y, &line, row.width);
  }
}

/// The lines inside a panel `width` cells wide: limits, tokens, then the agents.
fn lines(report: &Report, now: i64, width: usize) -> Vec<Line<'static>> {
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
    spans.push(Span::styled("█".repeat(filled), Style::new().fg(gradient(used))));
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
  use super::{height, lines};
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
}
