Done: 2026-12-08, PR #12

# Wall colors, Mbit/s and more big numbers

The numbers panel of #8 works on the office wall. Seen from across the room, the colors warn too early: 35% of a weekly AI limit, 55% CPU and 58 °C all show in yellow, as the scale turns yellow at a third and red at two thirds. The unused part of a gauge can't be told from the background, and the panel has room for more readings if the process list gives up half of its width instead of a third: the list on the wall needs NAME, CPU%, MEM and GPU%, not PID, USER, TIME or the POWER that the wall's user can't read.

## Behavior

### Colors

- One load scale everywhere (graphs, box titles, gauges, the process list): green below 75%, yellow from 75%, red from 90%.
- Temperatures on that scale, from their own limits: CPU and GPU yellow from 70 °C and red from 80 °C, the SSD yellow from 60 °C and red from 70 °C. Their gauges fill the same way: the CPU's at 58 °C is a little over half full.
- The fan: its speed over its maximum on the load scale, so the M1 Mac mini's idle 1,700 of 4,499 rpm is green.
- Memory pressure keeps the level of macOS: green when normal, yellow at a warning, red when critical.
- AI limits by their pace: the share used over the share of the window passed (at least a tenth of it), which is where the usage ends at the reset if it goes on like this. Green below 80%, yellow from 80%, red from 100%, as it would run out before the reset. The text view's limit gauges too.
- The unused part of a big-number gauge: full blocks in bright black (ANSI 8) instead of `░`.

### Numbers panel

- Half of the process box, at the same rows, when that half has room for three tiles: 44 columns (windows of 88 or more).
- Tiles of 14 cells: four columns and two rows at the wall's 120×32. In this order:
  1. `CPU %`, `mem pressure %`, `CPU °C`, `SSD °C`
  2. `net ↓ Mbps`, `net ↑ Mbps`, `disk MB/s`, `fan krpm`
  3. `GPU °C`, while the GPU sensors have a reading.
- `mem pressure %`: the memory pressure of Activity Monitor in its level's color, over a gauge. Left out without a reading.
- `disk MB/s`: the bytes read and written per second, in megabytes, over the history graph, scaled to its peak but at least 10 MB/s.
- Network in megabits per second, or Gbps from 999.5 Mbps. Three digits in tiles of 16 cells or more (`0.12`, `1.25`, `12.5`, `125`); in narrower ones, such as the wall's 13 and 14, a decimal only below 10 (`0.1`, `12`), so a blank stays between the values.
- A dot in big digits takes one cell instead of three.

### Process list

- TIME, USER, POWER and PID go, in this order, while NAME would get fewer than 32 cells; then GPU%, MEM and CPU% while it would get fewer than 8. The sorted column and NAME always stay. On the wall's half: NAME, CPU%, MEM, GPU%.

Compatibility: no change to JSON, Prometheus, the library API or the config. The colors and the process columns change for every TUI user: in an 80-column window TIME and USER go.

## Decisions

- One scale instead of thirds: yellow and red mean something to act on, not a third of the range. The graphs' bars turn mostly green; their height still shows the load.
- Red from 90% rather than at 100%: a sample rarely reads exactly 100%, and 90% is already saturated.
- Temperatures as agreed: CPU and GPU 70 and 80 °C; Apple Silicon throttles only around 100 °C, so this shows a busy Mac early. The SSD 60 and 70 °C, the usual rating of NAND.
- The pace rather than the share used for AI limits: 50% after a day of a week is a problem, 90% an hour before the reset isn't. A tenth of the window at least, so the first minutes don't jump to red.
- Megabits for the network, as a speed; megabytes for the disk, as an amount of data.
- Memory pressure and disk traffic as the new tiles: the M1 Mac mini sat at a memory pressure warning with 15.5 of 16 GB swap used while the disks read 115 MB/s. Both are in `Metrics` already.

## Checklist

- [x] Colors: the load scale, temperatures, fan, memory pressure, pace, gauge background
- [x] Panel: half the box, tiles of 14, the narrow dot, Mbps, memory pressure and disk tiles
- [x] Process list: the new drop order
- [x] Help and readme
- [ ] By hand: the wall at 120×32 in foot

## Result

One PR, #12, of 52 production lines on top of #10.

By hand on the Mac mini M1 with macOS 27.2: the build with the wall's settings at 120×32 in GNU screen shows NAME, CPU%, MEM and GPU% beside two rows of four tiles; `macmon pipe` read a memory pressure of 70% at the warning level and 115 MB/s read and 90 MB/s written while Xcode and the Simulator ran. Not by hand: a red AI pace, a critical memory pressure, traffic in Gbps and a GPU temperature in a window wide enough for its tile.
