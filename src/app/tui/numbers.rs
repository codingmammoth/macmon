//! Numbers panel (`n`): big digits beside the process list, readable from across a room: CPU usage,
//! memory pressure, CPU and SSD temperature, network and disk traffic and the fan.

use ratatui::Frame;
use ratatui::layout::Rect;

use super::App;
use super::agent_panels::{BIG_ROWS, Tile, Under, render_tile};
use super::boxes::{CHIP_WARM, SSD_WARM, Titles, draw_box, temp_ratio};
use super::theme::{self, gradient, heading};

/// Cells of a tile: a blank, three big digits and a dot.
pub(super) const TILE_WIDTH: u16 = 14;
/// Least tile width for three digits of a fraction (`0.12`): a wider blank between the tiles, so
/// their values don't run together.
const PRECISE_WIDTH: u16 = 16;
/// Least full height of a network graph in bytes per second (1 Mbps), so idle traffic stays low.
const NET_FLOOR: u64 = 125_000;
/// The same for the disk graph: 10 MB/s.
const DISK_FLOOR: u64 = 10_000_000;

/// `value` with the first unit, or a thousandth of it with the second from 999.5: three digits
/// when `precise` (`0.12`, `1.25`, `12.5`, `125`), else a decimal only below 10 (`0.1`, `12`).
fn scaled(value: f64, units: [&'static str; 2], precise: bool) -> (String, &'static str) {
  let (value, unit) = if value < 999.5 { (value, units[0]) } else { (value / 1e3, units[1]) };
  let decimals = match precise {
    true if value < 9.995 => 2,
    true if value < 99.95 => 1,
    false if value < 9.95 => 1,
    _ => 0,
  };
  (format!("{value:.decimals$}"), unit)
}

/// Tile of a temperature: whole degrees over a gauge, both in the color of `temp_ratio`.
fn temp(label: &str, celsius: f32, warm: f32) -> Tile {
  let ratio = temp_ratio(celsius, warm);
  let value = format!("{celsius:.0}");
  Tile { label: label.into(), value, color: gradient(ratio), under: Under::Gauge(ratio) }
}

impl App {
  /// The tiles with a reading, in the order they fill the panel; rates `precise` as `scaled`.
  pub(super) fn number_tiles(&self, precise: bool) -> Vec<Tile> {
    let cpu = self.cpu.ratio(self.cfg.ratio_mode);
    let mut tiles = vec![Tile {
      label: "CPU %".into(),
      value: format!("{:.0}", cpu.ratio * 100.0),
      color: gradient(cpu.ratio),
      under: Under::Graph { data: cpu.items.clone(), max: Some(100), floor: 0 },
    }];
    if let Some(percent) = self.mem.pressure_percent {
      let color = theme::level(self.mem.pressure_level.unwrap_or(0));
      let (value, under) = (percent.to_string(), Under::Gauge(f64::from(percent) / 100.0));
      tiles.push(Tile { label: "mem pressure %".into(), value, color, under });
    }
    tiles.extend(self.cpu_temp.last().map(|celsius| temp("CPU °C", celsius, CHIP_WARM)));
    tiles.extend(self.ssd_temp.last().map(|celsius| temp("SSD °C", celsius, SSD_WARM)));
    let rates = [
      ("net ↓", &self.net_in, 8e-6, ["Mbps", "Gbps"], NET_FLOOR),
      ("net ↑", &self.net_out, 8e-6, ["Mbps", "Gbps"], NET_FLOOR),
      ("disk", &self.disk, 1e-6, ["MB/s", "GB/s"], DISK_FLOOR),
    ];
    for (name, store, scale, units, floor) in rates {
      let Some(&bytes) = store.items.first() else { continue };
      let (value, unit) = scaled(bytes as f64 * scale, units, precise);
      let under = Under::Graph { data: store.items.clone(), max: None, floor };
      tiles.push(Tile { label: format!("{name} {unit}"), value, color: theme::TEXT, under });
    }
    if let Some(fan) = self.fans.fastest() {
      let ratio = fan.max_rpm.map_or(0.0, |max| f64::from(fan.rpm) / f64::from(max));
      let value = format!("{:.1}", f64::from(fan.rpm) / 1000.0);
      let under = Under::Gauge(ratio);
      tiles.push(Tile { label: "fan krpm".into(), value, color: gradient(ratio), under });
    }
    tiles
  }

  /// The panel in `area`: the tiles row by row in rows of `BIG_ROWS`, in as few columns of at least
  /// `TILE_WIDTH` as hold them all, so the rows are even and the tiles as wide as they can be.
  pub(super) fn render_numbers(&self, f: &mut Frame, area: Rect) {
    let inner = draw_box(f, area, Titles::new(vec![heading("now")]));
    let rows = (inner.height / BIG_ROWS).max(1);
    let needed = (self.number_tiles(false).len() as u16).div_ceil(rows);
    let cols = (inner.width / TILE_WIDTH).clamp(1, needed.max(1));
    let tiles = self.number_tiles(inner.width / cols >= PRECISE_WIDTH);
    let edge =
      |col: u16| inner.x + (u32::from(inner.width) * u32::from(col) / u32::from(cols)) as u16;
    let shown = usize::from(cols * (inner.height / BIG_ROWS));
    for (i, tile) in (0..).zip(tiles.iter().take(shown)) {
      let (row, col) = (i / cols, i % cols);
      let x = edge(col) + 1;
      let y = inner.y + row * BIG_ROWS;
      let area = Rect { x, y, width: edge(col + 1).saturating_sub(x), height: BIG_ROWS };
      render_tile(f.buffer_mut(), area, tile);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::scaled;

  #[test]
  fn rates_fit_three_digits_with_the_unit_apart() {
    let mbps = [0.004, 0.124, 1.25, 9.96, 9.996, 12.46, 125.4, 999.4, 999.6, 1250.0];
    let shown = |precise| {
      let values = mbps.into_iter().map(|v| scaled(v, ["Mbps", "Gbps"], precise));
      values.map(|(value, unit)| format!("{value} {unit}")).collect::<Vec<_>>()
    };
    let precise = ["0.00", "0.12", "1.25", "9.96", "10.0", "12.5", "125", "999", "1.00", "1.25"];
    let narrow = ["0.0", "0.1", "1.2", "10", "10", "12", "125", "999", "1.0", "1.2"];
    for (precise, values) in [(true, precise), (false, narrow)] {
      let units = ["Mbps"; 8].into_iter().chain(["Gbps"; 2]);
      let expected: Vec<_> = values.iter().zip(units).map(|(v, u)| format!("{v} {u}")).collect();
      assert_eq!(shown(precise), expected, "precise: {precise}");
    }
  }
}
