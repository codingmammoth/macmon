//! Numbers panel (`n`): big digits beside the process list, readable from across a room: CPU usage,
//! power, CPU and SSD temperature, the air temperature of a USB thermometer, the fan, network and
//! disk traffic. The RAM box shows RAM, swap and memory pressure in digits too.

use std::iter;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::App;
use super::agent_panels::{
  BIG_ROWS, Tile, Under, big, big_width, render_tile, small, small_width, tile_areas,
};
use super::boxes::{CHIP_HEAT, GIB, SSD_HEAT, TOTAL_FLOOR_MW, Titles, draw_box, temp_ratio};
use super::store::ratio;
use super::theme::{self, gradient, heading};

/// Fewest graph rows left under the RAM tiles; a lower RAM box shows the digits alone.
const RAM_GRAPH_MIN: u16 = 3;
/// Rows of digits, big or small.
const DIGIT_ROWS: u16 = 3;
/// Air temperature (°C) of a USB thermometer where the load gradient turns yellow, and red: warm
/// for a room, or a closed rack without fans.
const AIR_HEAT: (f32, f32) = (35.0, 40.0);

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
fn temp(label: &str, celsius: f32, heat: (f32, f32)) -> Tile {
  let ratio = temp_ratio(celsius, heat);
  let value = format!("{celsius:.0}");
  Tile { label: label.into(), value, color: gradient(ratio), under: Under::Gauge(ratio) }
}

impl App {
  /// The tiles with a reading in rows by kind: the load (CPU, power and the fan), the
  /// temperatures, the traffic.
  pub(super) fn number_rows(&self) -> [Vec<Tile>; 3] {
    let cpu = self.cpu.ratio(self.cfg.ratio_mode);
    let mut load = vec![Tile {
      label: "CPU %".into(),
      value: format!("{:.0}", cpu.ratio * 100.0),
      color: gradient(cpu.ratio),
      under: Under::Graph { data: cpu.items.clone(), max: Some(100), floor: 0 },
    }];
    let (_, power) = self.total_power();
    if power.items.first().is_some_and(|&mw| mw > 0) {
      let (value, unit) = scaled(power.top_value, ["W", "kW"]);
      let under = Under::Graph { data: power.items.clone(), max: None, floor: TOTAL_FLOOR_MW };
      load.push(Tile { label: format!("power {unit}"), value, color: theme::TEXT, under });
    }
    if let Some(fan) = self.fans.fastest() {
      let ratio = fan.max_rpm.map_or(0.0, |max| f64::from(fan.rpm) / f64::from(max));
      let value = format!("{:.1}", f64::from(fan.rpm) / 1000.0);
      let under = Under::Gauge(ratio);
      load.push(Tile { label: "fan krpm".into(), value, color: gradient(ratio), under });
    }
    let temps = [
      self.cpu_temp.last().map(|celsius| temp("CPU °C", celsius, CHIP_HEAT)),
      self.ssd_temp.last().map(|celsius| temp("SSD °C", celsius, SSD_HEAT)),
      match self.usb_temp {
        Some(celsius) => Some(temp("air °C", celsius, AIR_HEAT)),
        // read before: unplugged, silent, or `macmon agents` stopped
        None if self.usb_seen => {
          let (label, under) = ("air °C · no data".into(), Under::Gauge(0.0));
          Some(Tile { label, value: "?".into(), color: theme::DIM, under })
        }
        None => None,
      },
    ];
    let mut traffic = Vec::new();
    let rates = [
      ("net ↓", &self.net_in, 8e-6, ["Mbps", "Gbps"], NET_FLOOR),
      ("net ↑", &self.net_out, 8e-6, ["Mbps", "Gbps"], NET_FLOOR),
      ("disk", &self.disk, 1e-6, ["MB/s", "GB/s"], DISK_FLOOR),
    ];
    for (name, store, scale, units, floor) in rates {
      let Some(&bytes) = store.items.first() else { continue };
      let (value, unit) = scaled(bytes as f64 * scale, units);
      let under = Under::Graph { data: store.items.clone(), max: None, floor };
      traffic.push(Tile { label: format!("{name} {unit}"), value, color: theme::TEXT, under });
    }
    [load, temps.into_iter().flatten().collect(), traffic]
  }

  /// RAM usage, swap and memory pressure across the top of the RAM box's `inner`; returns the rows
  /// left for the graph. With room for `RAM_GRAPH_MIN` graph rows under them and a blank row
  /// between, they are big tiles as in the numbers panel; lower, digits alone, their labels on the
  /// box's top border (the wall: 3 rows): big ones with the swap in whole GB, or small ones with
  /// room above and below while a value is too wide for big ones (`100`). Nothing when a value
  /// doesn't fit even so. RAM usage is neutral, as macOS fills the RAM by design; the pressure is
  /// in load colors.
  pub(super) fn render_ram_tiles(&self, buf: &mut Buffer, inner: Rect) -> Rect {
    let mem = &self.mem;
    let count = 1 + u16::from(mem.swap_total > 0) + u16::from(mem.pressure_percent.is_some());
    let fits = |areas: &[Rect], tiles: &[Tile], width: fn(&str) -> usize| {
      areas.iter().zip(tiles).all(|(area, tile)| width(&tile.value) <= usize::from(area.width))
    };
    if inner.height > BIG_ROWS + RAM_GRAPH_MIN && inner.width / count >= TILE_WIDTH {
      let tiles = self.ram_tiles(false);
      let areas = tile_areas(Rect { height: BIG_ROWS, ..inner }, tiles.len());
      if !fits(&areas, &tiles, big_width) {
        return inner;
      }
      for (area, tile) in areas.iter().zip(&tiles) {
        render_tile(buf, *area, tile);
      }
      return Rect { y: inner.y + BIG_ROWS + 1, height: inner.height - BIG_ROWS - 1, ..inner };
    }
    if inner.height < DIGIT_ROWS || inner.y == 0 {
      return inner;
    }
    let areas = tile_areas(Rect { height: DIGIT_ROWS, ..inner }, usize::from(count));
    let (tiles, digits): (_, fn(&str) -> [String; 3]) = match self.ram_tiles(true) {
      tiles if fits(&areas, &tiles, big_width) => (tiles, big),
      _ => match self.ram_tiles(false) {
        tiles if fits(&areas, &tiles, small_width) => (tiles, small),
        _ => return inner,
      },
    };

    let border = inner.y - 1;
    let line = "─".repeat(inner.width.into());
    buf.set_string(inner.x, border, line, Style::new().fg(theme::BORDER));
    for (area, tile) in areas.iter().zip(&tiles) {
      // the first word of a label wider than its digits' share: `pressure`
      let label = match tile.label.split_once(' ') {
        Some((word, _)) if tile.label.len() > usize::from(area.width) => word,
        _ => &tile.label,
      };
      buf.set_span(area.x, border, &heading(label), area.width);
      for (y, row) in (area.y..).zip(digits(&tile.value)) {
        buf.set_string(area.x, y, row, Style::new().fg(tile.color));
      }
    }
    Rect { y: inner.y + DIGIT_ROWS, height: inner.height - DIGIT_ROWS, ..inner }
  }

  /// Tiles of the RAM box: RAM usage, swap (`17.7`, or `18` in `whole_gb`) and the pressure when
  /// read.
  fn ram_tiles(&self, whole_gb: bool) -> Vec<Tile> {
    let mem = &self.mem;
    let load = ratio(mem.ram_usage as f64, mem.ram_total as f64);
    let value = format!("{:.0}", load * 100.0);
    let mut tiles =
      vec![Tile { label: "RAM %".into(), value, color: theme::TEXT, under: Under::Gauge(load) }];
    if mem.swap_total > 0 {
      let swap = mem.swap_usage as f64 / GIB;
      let (value, unit) =
        if whole_gb { (format!("{swap:.0}"), "GB") } else { scaled(swap, ["GB", "TB"]) };
      let under = Under::Text(format!("of {:.0} GB", mem.swap_total as f64 / GIB));
      tiles.push(Tile { label: format!("swap {unit}"), value, color: theme::TEXT, under });
    }
    if let Some(percent) = mem.pressure_percent {
      let ratio = f64::from(percent) / 100.0;
      let (value, color, under) = (percent.to_string(), gradient(ratio), Under::Gauge(ratio));
      tiles.push(Tile { label: "pressure %".into(), value, color, under });
    }
    tiles
  }

  /// The panel in `area`, in rows of `BIG_ROWS`: a row per kind of tile when they fit, in columns
  /// of at least `TILE_WIDTH`. Otherwise the tiles in order, the fan after the temperatures, in as
  /// few columns as hold them all, so the rows are even and the tiles as wide as they can be; the
  /// last tiles are left out when they don't fit.
  pub(super) fn render_numbers(&self, f: &mut Frame, area: Rect) {
    let inner = draw_box(f, area, Titles::new(vec![heading("now")]));
    let (fit, most) = (inner.height / BIG_ROWS, inner.width / TILE_WIDTH);
    let [mut load, temps, traffic] = self.number_rows();
    let kinds = [&load, &temps, &traffic].map(Vec::len);
    let by_kind = kinds.iter().filter(|&&len| len > 0).count() <= usize::from(fit)
      && kinds.iter().all(|&len| len <= usize::from(most));
    let rows: Vec<Vec<Tile>> = if by_kind {
      [load, temps, traffic].into_iter().filter(|row| !row.is_empty()).collect()
    } else {
      let fan = self.fans.fastest().and_then(|_| load.pop());
      let tiles: Vec<_> = load.into_iter().chain(temps).chain(fan).chain(traffic).collect();
      let needed = (tiles.len() as u16).div_ceil(fit.max(1));
      let cols = usize::from(most.clamp(1, needed.max(1)));
      let mut tiles = tiles.into_iter().peekable();
      iter::from_fn(|| tiles.peek().is_some().then(|| tiles.by_ref().take(cols).collect()))
        .collect()
    };
    let cols = rows.iter().map(Vec::len).max().unwrap_or(1) as u16;
    let edge =
      |col: u16| inner.x + (u32::from(inner.width) * u32::from(col) / u32::from(cols)) as u16;
    for (row, tiles) in (0..fit).zip(&rows) {
      for (col, tile) in (0..).zip(tiles) {
        let x = edge(col) + 1;
        let y = inner.y + row * BIG_ROWS;
        let area = Rect { x, y, width: edge(col + 1).saturating_sub(x), height: BIG_ROWS };
        render_tile(f.buffer_mut(), area, tile);
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use ratatui::style::Color::{Green, Red, Yellow};

  use super::{AIR_HEAT, scaled, temp};

  #[test]
  fn a_cage_without_fans_turns_yellow_from_35_and_red_from_40_degrees() {
    let colors = [20.0, 34.9, 35.0, 39.9, 40.0, 55.0].map(|c| temp("air °C", c, AIR_HEAT).color);
    assert_eq!(colors, [Green, Green, Yellow, Yellow, Red, Red]);
  }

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
