//! Numbers panel (`n`): big digits beside the process list, readable from across a room: CPU usage
//! and temperature, power, memory pressure, SSD temperature, the fan, network and disk traffic.

use ratatui::Frame;
use ratatui::layout::Rect;

use super::App;
use super::agent_panels::{BIG_ROWS, Tile, Under, render_tile};
use super::boxes::{CHIP_WARM, SSD_WARM, TOTAL_FLOOR_MW, Titles, draw_box, temp_ratio};
use super::theme::{self, gradient, heading};

/// Narrowest tile: a blank, three big digits and a dot (`0.12`, 13 cells), and a blank of two, so
/// the values of tiles side by side don't run together.
pub(super) const TILE_WIDTH: u16 = 16;
/// Least full height of a network graph in bytes per second (1 Mbps), so idle traffic stays low.
const NET_FLOOR: u64 = 125_000;
/// The same for the disk graph: 10 MB/s.
const DISK_FLOOR: u64 = 10_000_000;

/// `value` in three digits (`0.12`, `1.25`, `12.5`, `125`) with the first unit, or a thousandth
/// of it with the second from 999.5.
fn scaled(value: f64, units: [&'static str; 2]) -> (String, &'static str) {
  let (value, unit) = if value < 999.5 { (value, units[0]) } else { (value / 1e3, units[1]) };
  let decimals = if value < 9.995 {
    2
  } else if value < 99.95 {
    1
  } else {
    0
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
  /// The tiles with a reading, in the order they fill the panel, three to a row from the CPU over
  /// memory, storage and fan to the traffic.
  pub(super) fn number_tiles(&self) -> Vec<Tile> {
    let cpu = self.cpu.ratio(self.cfg.ratio_mode);
    let mut tiles = vec![Tile {
      label: "CPU %".into(),
      value: format!("{:.0}", cpu.ratio * 100.0),
      color: gradient(cpu.ratio),
      under: Under::Graph { data: cpu.items.clone(), max: Some(100), floor: 0 },
    }];
    tiles.extend(self.cpu_temp.last().map(|celsius| temp("CPU °C", celsius, CHIP_WARM)));
    let (_, power) = self.total_power();
    if power.items.first().is_some_and(|&mw| mw > 0) {
      let (value, unit) = scaled(power.top_value, ["W", "kW"]);
      let under = Under::Graph { data: power.items.clone(), max: None, floor: TOTAL_FLOOR_MW };
      tiles.push(Tile { label: format!("power {unit}"), value, color: theme::TEXT, under });
    }
    if let Some(percent) = self.mem.pressure_percent {
      let color = theme::level(self.mem.pressure_level.unwrap_or(0));
      let (value, under) = (percent.to_string(), Under::Gauge(f64::from(percent) / 100.0));
      tiles.push(Tile { label: "mem pressure %".into(), value, color, under });
    }
    tiles.extend(self.ssd_temp.last().map(|celsius| temp("SSD °C", celsius, SSD_WARM)));
    if let Some(fan) = self.fans.fastest() {
      let ratio = fan.max_rpm.map_or(0.0, |max| f64::from(fan.rpm) / f64::from(max));
      let value = format!("{:.1}", f64::from(fan.rpm) / 1000.0);
      let under = Under::Gauge(ratio);
      tiles.push(Tile { label: "fan krpm".into(), value, color: gradient(ratio), under });
    }
    let rates = [
      ("net ↓", &self.net_in, 8e-6, ["Mbps", "Gbps"], NET_FLOOR),
      ("net ↑", &self.net_out, 8e-6, ["Mbps", "Gbps"], NET_FLOOR),
      ("disk", &self.disk, 1e-6, ["MB/s", "GB/s"], DISK_FLOOR),
    ];
    for (name, store, scale, units, floor) in rates {
      let Some(&bytes) = store.items.first() else { continue };
      let (value, unit) = scaled(bytes as f64 * scale, units);
      let under = Under::Graph { data: store.items.clone(), max: None, floor };
      tiles.push(Tile { label: format!("{name} {unit}"), value, color: theme::TEXT, under });
    }
    tiles
  }

  /// The panel in `area`: the tiles row by row in rows of `BIG_ROWS`, in as few columns of at least
  /// `TILE_WIDTH` as hold them all, so the rows are even and the tiles as wide as they can be; the
  /// last tiles are left out when they don't fit.
  pub(super) fn render_numbers(&self, f: &mut Frame, area: Rect) {
    let inner = draw_box(f, area, Titles::new(vec![heading("now")]));
    let tiles = self.number_tiles();
    let needed = (tiles.len() as u16).div_ceil((inner.height / BIG_ROWS).max(1));
    let cols = (inner.width / TILE_WIDTH).clamp(1, needed.max(1));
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
    let shown =
      mbps.map(|v| scaled(v, ["Mbps", "Gbps"])).map(|(value, unit)| format!("{value} {unit}"));
    let values = ["0.00", "0.12", "1.25", "9.96", "10.0", "12.5", "125", "999", "1.00", "1.25"];
    let units = ["Mbps"; 8].into_iter().chain(["Gbps"; 2]);
    let expected: Vec<_> = values.iter().zip(units).map(|(v, u)| format!("{v} {u}")).collect();
    assert_eq!(shown.to_vec(), expected);
  }
}
