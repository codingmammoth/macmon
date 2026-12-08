Done: 2026-12-08, PR #10

# Big numbers beside the process list

The office wall shows macmon all day, read from across the room. The agent panels showed that big digits work there; this adds a panel of them for the Mac itself: CPU usage and temperature, SSD temperature, network traffic and the fan. It sits beside the process list, which keeps its height and gives up the right third of its width. The SSD temperature is a new metric.

The wall now runs macmon in foot under cage on its ODROID (Debian 13), which draws every glyph macmon uses. On the bare Linux console before, the text of the previous session stayed wherever a frame drew blanks: that console has no alternate screen, and macmon doesn't clear the screen when it starts. GNU screen without `altscreen` shows the same.

## Behavior

### A blank screen at start

- The TUI clears the screen right after it enters the alternate screen, so the first frame starts from a blank screen also where there is none.

### Numbers panel

- `n` shows and hides it, saved as `show_numbers` (default `true`). It takes the right third of the process box, at the same rows, when that third is at least 38 columns (windows of 114 or more) and 7 rows; otherwise the process list keeps the whole width.
- Title `now`. Tiles like those of the agent panels: a label, the value in 3-row digits and a line under it, 5 rows. As many columns of 12 cells as fit (3 at 40 columns) and as many rows as fit (2 in the wall's 13-row process box), filled in this order; a tile without a reading is left out:
  1. `CPU %`: all cores, in the `freq` / `raw` mode of `r`, in the load color; under it the history graph.
  2. `CPU °C`: the temperature of the CPU power box; under it a gauge from 30 to 100 °C, both in the temperature color of the power box.
  3. `SSD °C`: the new SSD temperature, the same way.
  4. `net ↓ kB/s` or `MB/s`: bytes received per second by Ethernet and Wi-Fi (`net_in`); under it the history graph, scaled to its peak but at least 100 kB/s.
  5. `net ↑ …`: bytes sent (`net_out`), the same way.
  6. `fan krpm`: the fastest fan in thousands of rpm (`1.7`); under it a gauge to its maximum.
  7. `GPU °C`, while the GPU sensors have a reading.
- The unit goes in the label, so every value fits three digits: `100` for all cores busy, `950` kB/s, `1.2` MB/s, `12` MB/s.

### SSD temperature

- `temp.ssd_temp_avg` in JSON (Celsius, `null` without a sensor), `macmon_ssd_temp_celsius` in Prometheus, `TempMetrics::ssd_temp_avg` in the library.
- Where the SMC has the CPU temperature keys: the SMC key `TH0x`. Otherwise, on the IOHID path of the CPU and GPU temperatures: the average of the `NAND CH* temp` sensors.
- Both are in `macmon debug` already: `TH0x` under SMC temp sensors, `NAND CH0 temp` under IOHID.

Compatibility: JSON and Prometheus gain one field each. `TempMetrics` gains a public field, which breaks code that builds it with a struct literal without `..Default::default()`. One new config field, `show_numbers`, which released versions ignore. No new dependency; all of the panel is CLI code behind the `app` feature.

## Decisions

- The wall's glyphs are fixed on the ODROID (foot under cage), not with a console mode in macmon: Debian's console fonts lack the eighth blocks, half blocks and rounded corners, and foot draws them itself at any size.
- The blank screen is still fixed in macmon: it is macmon that assumes one.
- On by default, unlike the agent panels: it needs a window of 114 columns, so other terminals look the same, and the wall needs no setting.
- Network from macmon's own byte counters of the Mac. vnStat on the ODROID counts only the ODROID's traffic; today's totals of vnStat on the Mac would mean running it from macmon, left for later.
- Units in the labels rather than in the digits: three digits fit three tiles in 40 columns.
- Graphs for CPU and network, which change from second to second; gauges for temperatures and the fan, which change slowly.
- No setting for the graph height: at the wall's 120×32 the graphs take 12 of the 32 rows.

## Checklist

- [x] PR 1: clear the screen when the TUI starts, with a test of the escape sequence
- [x] PR 2: SSD temperature: SMC `TH0x`, IOHID `NAND CH*`, JSON, Prometheus, readme
- [x] PR 2: the numbers panel, `n` and `show_numbers`, help and readme
- [x] By hand: `TH0x` and `NAND CH0 temp` under disk writes, `macmon pipe` on the Mac mini M1 (macOS 27.2)
- [x] By hand: the wall at 120×32 in foot

## Result

Two stacked PRs: #9 of 9 production lines clears the screen, #10 of 192 adds the SSD temperature and the panel.

By hand on a Mac mini M1 with macOS 27.2: under disk writes `TH0x` rose from 34.4 to 38.8 °C and `NAND CH0 temp` from 33 to 41 °C, while both stayed flat under a CPU load that took the CPU from 37 to 51 °C. `macmon pipe` gives `ssd_temp_avg` 35.4 °C, `net_in` 8–212 kB/s, `net_out` 3–8 kB/s and the fan at 1,694 of 4,499 rpm. In GNU screen without `altscreen`, 17 of 32 rows kept the previous session's text before #9 and none after it. On the wall, the build of #10 at 120×32 in foot shows the panel's six tiles in two rows beside a process list of 80 columns, with the agent panels and graphs unchanged. Not by hand: the IOHID path on a Mac without the SMC CPU keys, a Mac without `TH0x` and a Mac with two fans.
