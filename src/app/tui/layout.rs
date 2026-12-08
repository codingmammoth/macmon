//! Screen layout: the metric boxes of the original macmon in the top part of the screen and the
//! process list in the rest, or in fewer rows with a cap on them; the agent panels, when shown,
//! between the two.
//!
//! The metrics box holds two rows of boxes: one per CPU cluster, then GPU and RAM on top, CPU /
//! GPU / ANE / total power below. The boxes of a row split its width evenly, the rows split the
//! height (the top row gets the odd one). One structure at every size, only the scale changes.
//! Without power sources (a VM) the power row is left out and the top row takes the height.

use ratatui::layout::{Margin, Rect};

/// Share of the screen height for the metrics box over the process list, in percent.
const METRICS_HEIGHT_PCT: u32 = 40;
/// Lowest metrics box over the process list: two rows of boxes with one graph row each, plus the
/// borders.
const METRICS_MIN_HEIGHT: u16 = 8;
/// The same without the power row: one row of boxes.
const METRICS_ROW_MIN_HEIGHT: u16 = 5;
/// Fewest process rows worth showing; with less room the process list is auto-hidden.
const PROC_MIN_ROWS: u16 = 3;
/// Rows of the process box besides the process rows: borders and the table header.
const PROC_CHROME: u16 = 3;
/// Narrowest agent panel beside another, room for its big digits; in narrower windows they are
/// stacked.
const PANEL_MIN_WIDTH: u16 = 40;
/// Lowest agent panel: its borders and one line.
const PANEL_MIN_HEIGHT: u16 = 3;
/// Narrowest process list beside the numbers panel: a NAME of 16 cells and the load columns.
const PROC_BESIDE_NUMBERS: u16 = 40;
/// Lowest numbers panel: a row of tiles and the borders.
const NUMBERS_MIN_HEIGHT: u16 = 7;

/// One box of the metrics box: a title over a history graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Metric {
  /// CPU cluster, by index into the cluster list.
  Cluster(usize),
  Gpu,
  Ram,
  CpuPower,
  GpuPower,
  AnePower,
  /// System power, or CPU + GPU + ANE without the system power sensor.
  TotalPower,
}

/// Rectangles for one frame. Hidden parts are `None` / left out; every rect is non-empty.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct LayoutPlan {
  /// Metrics box, borders included.
  pub(super) top: Option<Rect>,
  /// Metric boxes inside the metrics box, borders included: the top row left to right, then the
  /// bottom row.
  pub(super) boxes: Vec<(Metric, Rect)>,
  /// Process box, borders included.
  pub(super) proc: Option<Rect>,
  /// Agent panels, borders included, in the order of their wanted heights; the ones without room
  /// are left out.
  pub(super) panels: Vec<Rect>,
  /// Numbers panel, borders included: the right of the process box.
  pub(super) numbers: Option<Rect>,
}

impl LayoutPlan {
  /// Shares the width of agent panels side by side by their `weights`, such as their tiles, so
  /// a panel of four tiles gets them as wide as one of three. Stacked panels keep the width.
  pub(super) fn weigh_panels(&mut self, weights: &[u16]) {
    let [first, .., last] = self.panels[..] else { return };
    if first.y == last.y && weights.len() == self.panels.len() {
      self.panels = split_weighted(Rect { width: last.right() - first.x, ..first }, weights);
    }
  }

  /// Gives the right of the process box to the numbers panel, when the list keeps
  /// `PROC_BESIDE_NUMBERS` and the panel a row of tiles (`NUMBERS_MIN_HEIGHT`): from the edge
  /// between the agent panels side by side above it when both sides keep `PROC_BESIDE_NUMBERS`,
  /// else three fifths.
  pub(super) fn split_numbers(&mut self) {
    let Some(proc) = &mut self.proc else { return };
    let aligned = match self.panels[..] {
      [first, .., last] if first.y == last.y => proc.right().checked_sub(first.right()),
      _ => None,
    };
    let fits = PROC_BESIDE_NUMBERS..=proc.width.saturating_sub(PROC_BESIDE_NUMBERS);
    let width = aligned.filter(|width| fits.contains(width));
    let width = width.unwrap_or((u32::from(proc.width) * 3 / 5) as u16);
    if proc.width - width >= PROC_BESIDE_NUMBERS && proc.height >= NUMBERS_MIN_HEIGHT {
      proc.width -= width;
      self.numbers = Some(Rect { x: proc.right(), width, ..*proc });
    }
  }
}

/// Boxes of the top row: CPU clusters, GPU, RAM.
fn top_row(clusters: usize) -> Vec<Metric> {
  let mut boxes: Vec<Metric> = (0..clusters).map(Metric::Cluster).collect();
  boxes.extend([Metric::Gpu, Metric::Ram]);
  boxes
}

/// Boxes of the bottom row: CPU, GPU, ANE and total power.
const BOTTOM_ROW: [Metric; 4] =
  [Metric::CpuPower, Metric::GpuPower, Metric::AnePower, Metric::TotalPower];

/// Height of the metrics box over the process list on a screen `height` rows tall:
/// `METRICS_HEIGHT_PCT` of it, rounded, but at least `METRICS_MIN_HEIGHT`.
fn metrics_height(height: u16) -> u16 {
  // a share of `height`, so it fits in u16
  let share = ((u32::from(height) * METRICS_HEIGHT_PCT + 50) / 100) as u16;
  share.max(METRICS_MIN_HEIGHT).min(height)
}

/// Height of the process box on a screen `height` rows tall: what the metrics box leaves, or
/// less with a cap of `rows` process rows. `0` is no cap; a cap under `PROC_MIN_ROWS` gets that
/// many rows.
fn proc_height(height: u16, rows: u16) -> u16 {
  let rest = height - metrics_height(height);
  match rows {
    0 => rest,
    rows => rest.min(rows.max(PROC_MIN_ROWS).saturating_add(PROC_CHROME)),
  }
}

/// `count` (at least one) boxes side by side splitting the width of `row` evenly; the odd cells
/// are spread between them. Boxes without cells are left out.
fn split_row(row: Rect, count: usize) -> impl Iterator<Item = Rect> {
  let (width, count) = (u64::from(row.width), count as u64);
  // offsets stay within `row.width`, so they fit in u16
  let edge = move |i: u64| (width * i / count) as u16;
  (0..count)
    .map(move |i| Rect { x: row.x + edge(i), width: edge(i + 1) - edge(i), ..row })
    .filter(|r| !r.is_empty())
}

/// `row` split into boxes as wide as their `weights` say, side by side.
fn split_weighted(row: Rect, weights: &[u16]) -> Vec<Rect> {
  let total = weights.iter().map(|&w| u64::from(w)).sum::<u64>().max(1);
  let mut sum = 0;
  let mut edges = vec![0];
  for &weight in weights {
    sum += u64::from(weight);
    // at most `row.width`, as `sum` is at most `total`
    edges.push((u64::from(row.width) * sum / total) as u16);
  }
  edges.windows(2).map(|e| Rect { x: row.x + e[0], width: e[1] - e[0], ..row }).collect()
}

/// The agent panels in `band`: side by side at its height, or stacked at their `wanted` heights
/// while they get at least `PANEL_MIN_HEIGHT` rows.
fn place_panels(band: Rect, wanted: &[u16], side_by_side: bool) -> Vec<Rect> {
  if side_by_side {
    return split_row(band, wanted.len()).collect();
  }
  let (mut panels, mut y) = (vec![], band.y);
  for &height in wanted {
    let height = height.min(band.bottom() - y);
    if height < PANEL_MIN_HEIGHT {
      break;
    }
    panels.push(Rect { y, height, ..band });
    y += height;
  }
  panels
}

/// Whether `area` has room for the process list under the metrics box: at least `PROC_MIN_ROWS`
/// process rows. The process list setting doesn't matter.
pub(super) fn procs_fit(area: Rect) -> bool {
  !area.is_empty() && area.height - metrics_height(area.height) >= PROC_MIN_ROWS + PROC_CHROME
}

/// Splits `area` into the metrics box and the process box below it.
///
/// With the process list on (`procs`), the metrics box takes `METRICS_HEIGHT_PCT` of the height
/// and the process box the rest; left with fewer than `PROC_MIN_ROWS` process rows, the process
/// list is auto-hidden. With a cap of `proc_rows` process rows (`0`: none), the process box is at
/// most that tall and the metrics box takes the rest. Without the list, the metrics box takes the
/// whole screen. Without `power`, the top row of boxes takes the whole metrics box.
///
/// Agent panels of the `panels` heights go between the two boxes: side by side when each gets
/// `PANEL_MIN_WIDTH` columns, else stacked. Their rows come from the process list while it fills
/// the screen, down to its fewest rows, then from the metrics box, down to its lowest.
pub(super) fn compute_layout(
  area: Rect,
  procs: bool,
  proc_rows: u16,
  panels: &[u16],
  clusters: usize,
  power: bool,
) -> LayoutPlan {
  let mut plan = LayoutPlan::default();
  if area.is_empty() {
    return plan;
  }

  let mut top = area;
  if procs && procs_fit(area) {
    let height = proc_height(area.height, proc_rows);
    top.height = area.height - height;
    plan.proc = Some(Rect { y: top.bottom(), height, ..area });
  }

  let count = u16::try_from(panels.len().max(1)).unwrap_or(u16::MAX);
  let side_by_side = area.width / count >= PANEL_MIN_WIDTH;
  let wanted: u16 =
    if side_by_side { panels.iter().copied().max().unwrap_or(0) } else { panels.iter().sum() };
  let spare_procs = match plan.proc {
    Some(proc) if proc_rows == 0 => proc.height - PROC_MIN_ROWS - PROC_CHROME,
    _ => 0,
  };
  let lowest = if power { METRICS_MIN_HEIGHT } else { METRICS_ROW_MIN_HEIGHT };
  let height = wanted.min(spare_procs + top.height.saturating_sub(lowest));
  if height >= PANEL_MIN_HEIGHT {
    let from_procs = height.min(spare_procs);
    if let Some(proc) = &mut plan.proc {
      (proc.y, proc.height) = (proc.y + from_procs, proc.height - from_procs);
    }
    top.height -= height - from_procs;
    let band = Rect { y: top.bottom(), height, ..area };
    plan.panels = place_panels(band, panels, side_by_side);
  }
  plan.top = Some(top);

  let inner = top.inner(Margin::new(1, 1));
  let upper = if power { inner.height.div_ceil(2) } else { inner.height };
  let rows = [
    (Rect { height: upper, ..inner }, top_row(clusters)),
    (Rect { y: inner.y + upper, height: inner.height - upper, ..inner }, BOTTOM_ROW.to_vec()),
  ];
  for (row, metrics) in rows {
    if row.is_empty() {
      continue;
    }
    let count = metrics.len();
    plan.boxes.extend(metrics.into_iter().zip(split_row(row, count)));
  }

  plan
}

#[cfg(test)]
mod tests {
  use ratatui::layout::{Margin, Rect};

  use super::{
    LayoutPlan, METRICS_MIN_HEIGHT, METRICS_ROW_MIN_HEIGHT, PANEL_MIN_HEIGHT, PROC_CHROME,
    PROC_MIN_ROWS, compute_layout, procs_fit,
  };

  #[test]
  fn metrics_take_40_percent_and_procs_the_rest() {
    // (width, height, metrics box height): 40 % of the height, rounded, but at least two rows of
    // boxes with a graph row each
    for (width, height, top) in [(200, 50, 20), (110, 32, 13), (80, 24, 10), (100, 15, 8)] {
      let plan = compute_layout(Rect::new(0, 0, width, height), true, 0, &[], 2, true);
      let ctx = format!("{width}x{height}");
      assert_eq!(plan.top, Some(Rect::new(0, 0, width, top)), "{ctx}");
      assert_eq!(plan.proc, Some(Rect::new(0, top, width, height - top)), "{ctx}");
    }
  }

  #[test]
  fn hidden_or_auto_hidden_list_gives_metrics_the_full_height() {
    let area = Rect::new(0, 0, 120, 40);
    let plan = compute_layout(area, false, 0, &[], 2, true);
    assert_eq!((plan.top, plan.proc), (Some(area), None));
    // 38 rows inside: 19 for each row of boxes
    assert!(plan.boxes.iter().all(|(_, r)| r.height == 19), "{plan:?}");

    // 100x13: an 8 rows metrics box would leave 5 rows, one short of the smallest process box
    let small = Rect::new(0, 0, 100, 13);
    let plan = compute_layout(small, true, 0, &[], 2, true);
    assert_eq!((plan.top, plan.proc), (Some(small), None));
    assert!(!procs_fit(small) && procs_fit(Rect { height: 14, ..small }));
  }

  #[test]
  fn a_row_cap_gives_the_metrics_box_the_rest() {
    // 200x50: 30 rows for the process box without a cap, 5 process rows and the chrome with one
    let area = Rect::new(0, 0, 200, 50);
    let plan = compute_layout(area, true, 5, &[], 2, true);
    assert_eq!(plan.top, Some(Rect::new(0, 0, 200, 42)));
    assert_eq!(plan.proc, Some(Rect::new(0, 42, 200, 5 + PROC_CHROME)));
    // the metric boxes grow with it: 40 rows inside, 20 for each row of boxes
    assert!(plan.boxes.iter().all(|(_, r)| r.height == 20), "{plan:?}");

    // a cap above the room changes nothing; one under the fewest rows gets that many
    assert_eq!(
      compute_layout(area, true, 100, &[], 2, true),
      compute_layout(area, true, 0, &[], 2, true)
    );
    let one = compute_layout(area, true, 1, &[], 2, true);
    assert_eq!(one.proc.map(|r| r.height), Some(PROC_MIN_ROWS + PROC_CHROME));

    // a window too small for the list keeps it hidden with a cap too
    assert_eq!(compute_layout(Rect::new(0, 0, 100, 13), true, 5, &[], 2, true).proc, None);
  }

  #[test]
  fn agent_panels_go_between_the_boxes() {
    // 200x50 with a cap of 10 process rows: side by side, their 9 rows from the metrics box
    let area = Rect::new(0, 0, 200, 50);
    let plan = compute_layout(area, true, 10, &[7, 9], 2, true);
    assert_eq!(plan.top, Some(Rect::new(0, 0, 200, 28)));
    assert_eq!(plan.panels, [Rect::new(0, 28, 100, 9), Rect::new(100, 28, 100, 9)]);
    assert_eq!(plan.proc, Some(Rect::new(0, 37, 200, 13)));

    // without a cap, from the process list first
    let plan = compute_layout(area, true, 0, &[7, 9], 2, true);
    assert_eq!(
      (plan.top, plan.proc),
      (Some(Rect::new(0, 0, 200, 20)), Some(Rect::new(0, 29, 200, 21)))
    );

    // 80x24: still side by side, as 40 columns hold the big digits, in fewer rows
    let plan = compute_layout(Rect::new(0, 0, 80, 24), true, 0, &[7, 7], 2, true);
    assert_eq!(plan.panels, [Rect::new(0, 10, 40, 7), Rect::new(40, 10, 40, 7)]);
    assert_eq!(plan.proc, Some(Rect::new(0, 17, 80, 7)));

    // 79x24: stacked, the list down to its fewest rows and the metrics box 2 rows lower; the
    // second panel gets what is left
    let plan = compute_layout(Rect::new(0, 0, 79, 24), true, 0, &[7, 9], 2, true);
    assert_eq!(plan.panels, [Rect::new(0, 8, 79, 7), Rect::new(0, 15, 79, 3)]);
    assert_eq!(plan.proc, Some(Rect::new(0, 18, 79, 6)));

    // no room: no panels, and the boxes as without them
    let small = Rect::new(0, 0, 100, 14);
    let plan = compute_layout(small, true, 0, &[7], 2, true);
    assert_eq!(plan, compute_layout(small, true, 0, &[], 2, true));
  }

  #[test]
  fn numbers_take_three_fifths_of_the_process_box_or_line_up_with_the_panels() {
    // the wall: 120x32, Codex and Claude panels and a cap of 10 process rows
    let mut plan = compute_layout(Rect::new(0, 0, 120, 32), true, 10, &[], 2, true);
    let proc = plan.proc.expect("process box");
    plan.split_numbers();
    assert_eq!(plan.proc, Some(Rect { width: 48, ..proc }));
    assert_eq!(plan.numbers, Some(Rect { x: 48, width: 72, ..proc }));

    // under the Codex and Claude panels: at the edge between them, Codex's three tiles of seven
    let mut plan = compute_layout(Rect::new(0, 0, 120, 32), true, 15, &[7, 7], 2, false);
    plan.weigh_panels(&[3, 4]);
    let proc = plan.proc.expect("process box");
    plan.split_numbers();
    assert_eq!(plan.proc, Some(Rect { width: 51, ..proc }));
    assert_eq!(plan.numbers, Some(Rect { x: 51, width: 69, ..proc }));
    // an edge that leaves either side under 40 columns: three fifths
    let mut plan = compute_layout(Rect::new(0, 0, 120, 32), true, 15, &[7, 7], 2, false);
    plan.weigh_panels(&[1, 4]);
    plan.split_numbers();
    assert_eq!(plan.numbers.map(|r| (r.x, r.width)), Some((48, 72)));

    // a list under 40 columns, a box under 7 rows, or no process list: the list keeps the width
    let cases = [(97, 32, 10, true), (120, 32, 1, true), (120, 32, 10, false)];
    for (width, height, rows, procs) in cases {
      let mut plan = compute_layout(Rect::new(0, 0, width, height), procs, rows, &[], 2, true);
      let proc = plan.proc;
      plan.split_numbers();
      assert_eq!((plan.proc, plan.numbers), (proc, None), "{width}x{height} rows={rows}");
    }
  }

  #[test]
  fn without_power_the_panels_get_the_rows_and_share_the_width_by_tiles() {
    // the wall: 120x32, 15 process rows, the Codex and Claude panels; with the power row the
    // metrics box keeps two rows of boxes and the panels get a row too few for big digits
    let heights = |power| {
      let plan = compute_layout(Rect::new(0, 0, 120, 32), true, 15, &[7, 7], 2, power);
      let panels = plan.panels.iter().map(|r| r.height).collect::<Vec<_>>();
      (plan.top.map(|r| r.height), panels, plan.proc.map(|r| r.height))
    };
    assert_eq!(heights(false), (Some(7), vec![7, 7], Some(18)));
    assert_eq!(heights(true), (Some(8), vec![6, 6], Some(18)));

    // Codex's three tiles and Claude's four; stacked panels keep the width
    let mut plan = compute_layout(Rect::new(0, 0, 120, 32), true, 15, &[7, 7], 2, false);
    plan.weigh_panels(&[3, 4]);
    assert_eq!(plan.panels.iter().map(|r| (r.x, r.width)).collect::<Vec<_>>(), [(0, 51), (51, 69)]);
    let mut stacked = compute_layout(Rect::new(0, 0, 70, 40), true, 0, &[7, 7], 2, true);
    let panels = stacked.panels.clone();
    stacked.weigh_panels(&[3, 4]);
    assert_eq!(stacked.panels, panels);
  }

  #[test]
  fn without_power_the_top_row_takes_the_power_row_height() {
    use super::Metric::*;
    // 200x50 with the process list: a 20 rows metrics box, 18 rows inside
    let area = Rect::new(0, 0, 200, 50);
    let with = compute_layout(area, true, 0, &[], 1, true);
    let rows =
      |plan: &LayoutPlan| plan.boxes.iter().map(|(m, r)| (*m, r.y, r.height)).collect::<Vec<_>>();
    assert_eq!(
      rows(&with),
      [
        (Cluster(0), 1, 9),
        (Gpu, 1, 9),
        (Ram, 1, 9),
        (CpuPower, 10, 9),
        (GpuPower, 10, 9),
        (AnePower, 10, 9),
        (TotalPower, 10, 9)
      ]
    );

    // the same metrics and process boxes, one row of boxes
    let without = compute_layout(area, true, 0, &[], 1, false);
    assert_eq!((without.top, without.proc), (with.top, with.proc));
    assert_eq!(rows(&without), [(Cluster(0), 1, 18), (Gpu, 1, 18), (Ram, 1, 18)]);
    let widths = |plan: &LayoutPlan| {
      plan.boxes.iter().map(|(_, r)| (r.x, r.width)).take(3).collect::<Vec<_>>()
    };
    assert_eq!(widths(&without), widths(&with));
  }

  #[test]
  fn boxes_stay_inside_and_never_overlap() {
    let widths = [1, 2, 3, 5, 10, 69, 80, 110, 200, 400];
    let heights = [1, 2, 3, 5, 8, 13, 14, 24, 50, 120];
    let caps = [0, 1, 5, u16::MAX];
    for (width, height) in widths.into_iter().flat_map(|w| heights.map(|h| (w, h))) {
      let area = Rect::new(3, 2, width, height);
      let cases = [(0, true, true), (2, false, true), (2, true, true), (3, true, true)];
      let cases = cases.into_iter().chain([(1, true, false), (2, false, false)]);
      let cases = cases.flat_map(|c| caps.map(|rows| (c, rows)));
      let cases = cases.flat_map(|c| [&[][..], &[7, 9]].map(|panels| (c, panels)));
      for (((clusters, procs, power), rows), panels) in cases {
        let plan = compute_layout(area, procs, rows, panels, clusters, power);
        let ctx = format!("{area:?} clusters={clusters} procs={procs} rows={rows} power={power}");
        let ctx = format!("{ctx} panels={panels:?}");

        // the metrics box on top, the process box at the bottom with no more rows than the cap,
        // the panels between them
        let top = plan.top.expect("metrics box");
        assert_eq!(plan.proc.is_some(), procs && procs_fit(area), "{ctx}");
        let lowest = if power { METRICS_MIN_HEIGHT } else { METRICS_ROW_MIN_HEIGHT };
        assert!(top.y == area.y && top.height >= lowest.min(area.height), "{ctx}");
        if let Some(proc) = plan.proc {
          assert_eq!((proc.x, proc.width, proc.bottom()), (area.x, area.width, area.bottom()));
          assert!(proc.height >= PROC_MIN_ROWS + PROC_CHROME, "{ctx}");
          assert!(rows == 0 || proc.height - PROC_CHROME <= rows.max(PROC_MIN_ROWS), "{ctx}");
        }
        let below = plan.proc.map_or(area.bottom(), |proc| proc.y);
        if plan.panels.is_empty() {
          assert_eq!(top.bottom(), below, "{ctx}: nothing between the boxes");
        }
        for (i, a) in plan.panels.iter().enumerate() {
          assert!(a.y >= top.bottom() && a.bottom() <= below, "{a:?} out of the band: {ctx}");
          assert!(a.height >= PANEL_MIN_HEIGHT && area.intersection(*a) == *a, "{a:?}: {ctx}");
          assert!(plan.panels[i + 1..].iter().all(|b| !a.intersects(*b)), "{ctx}");
        }

        // boxes sit inside the borders of the metrics box and never overlap
        let inner = top.inner(Margin::new(1, 1));
        for (i, (_, a)) in plan.boxes.iter().enumerate() {
          assert!(!a.is_empty() && inner.intersection(*a) == *a, "{a:?} out of {inner:?}: {ctx}");
          for (_, b) in &plan.boxes[i + 1..] {
            assert!(!a.intersects(*b), "{a:?} overlaps {b:?} in {ctx}");
          }
        }
      }
    }
  }
}
