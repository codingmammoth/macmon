Done: 2026-12-08, PR #14

# Wall: no power row, power in big numbers and room for the tokens

The wall reads its numbers from across the room, but the row of power boxes under the usage graphs isn't read there: the watts per component matter less than the total. Without that row the agent panels and the process box get its rows. The total power then moves into the `now` panel, and the Claude panel gets room for its fourth tile, today's tokens.

## Behavior

### Power row

- `w` hides and shows the row of power boxes under the usage graphs, saved as `show_power` in `~/.config/macmon.json` (default `true`). In the help.
- Without it the top boxes need one row of boxes (5 rows instead of 8), so the agent panels and the process list get the rows. VMs have no power row, as before.

### Numbers panel (`now`)

- A `power W` tile: the total power (the system's when macOS reports it, else the chip's), smoothed like the power boxes, in three digits (`0.12`, `12.5`, `125`, then kW), over its graph scaled to its peak but at least 5 W. Left out without a reading.
- In this order, three to a row on the wall: the load (`CPU %`, `mem pressure %`, `power W`), the temperatures and the fan (`CPU °C`, `SSD °C`, `fan krpm`), the traffic (`net ↓ Mbps`, `net ↑ Mbps`, `disk MB/s`).
- Under the agent panels side by side, the panel starts at the edge between them, so the process box lines up with the Codex panel above it: 51 of 120 columns on the wall. Three fifths as before without the panels, or when the edge would leave the list or the panel under 40 columns.
- Tiles of at least 16 cells, in as few columns as hold them all; the last tiles are left out when they don't fit. At 120×32: with `"proc_rows": 15` and no power row, three rows of three; with two rows, four columns of 17 and 18 cells, without `disk MB/s`.
- Three digits always, as tiles are 16 cells or more.

### Agent panels

- Side by side, the panels share the width by their number of tiles, so Claude's four tiles are as wide as Codex's three.
- The last tile stays `tokens today`: the total big, the output under it (`295M` over `1.2M out`).
- A value fits by the width its own tile gets, not that of the narrowest: in Claude's 69 columns the tiles are 14 and 15 cells, and `295M` takes 15.
- A limit's label is `week Thu 09:59` instead of `week · Thu 09:59`, so it fits a tile of 14 cells.

### Memory pressure

- In load colors, like CPU usage: yellow from 75%, red from 90%, in the `now` tile and the RAM box's graph and gauge. macOS gave its warning level from about 50%, which showed yellow on the wall all day.

Compatibility: a new config field, `show_power`, read as `true` when it's missing. No change to JSON, Prometheus or the library API. The agent panels' widths and limit labels, the numbers panel and the memory pressure colors change for every TUI user.

## Decisions

- Hide the power row rather than drop it: on a desk the watts per component are useful; on the wall the total is enough.
- The total power, not the chip's: it's what the Mac draws, and the chip's when macOS doesn't report the system's (as the `Total` power box does).
- A tile width of 16 rather than 14: nine tiles in two rows were 14 cells and cut labels; with 16 the last tile, disk traffic, goes, as agreed to be the least interesting.
- The total big, not the output: the total is mostly cached input read again on every turn (Claude: 295M against 1.2M output), so it follows how much the agents ran, monitoring and summing up reports included, which write little. The output was tried big on the wall and flipped back.
- `X/X running` stays as it is.
- Memory pressure by its percent rather than the level of macOS, which #12 kept: the warning level came at 59% and drew the eye to a Mac that had memory to spare.
- Weighted widths only for panels side by side; stacked panels keep the full width.
- One edge for the panels and the process box rather than three fifths under a split of three sevenths: the two boxes on the left line up, and the list gets 3 more columns of NAME.

## Checklist

- [x] `w` and `show_power`, the top boxes without the power row
- [x] The `power W` tile, the order, tiles of at least 16
- [x] Agent panels: widths by tiles, shorter limit labels
- [x] Help and readme
- [x] Memory pressure in load colors
- [x] The load, temperatures and traffic in rows; the process box lined up with the panel above
- [x] By hand: the wall at 120×32 in foot with `"show_power": false, "proc_rows": 15`

## Result

One PR, #14, of 58 production lines on top of #12.

By hand on the Mac mini M1 with macOS 27.2, on the wall at 120×32 in foot with `{"show_agents": true, "proc_rows": 15, "show_power": false}`: the top boxes in 7 rows; Codex at 0/0, week 35% and 2.9k output over 3.5M in all; Claude at 1/3, 5h 69%, week 17% and 1.1M output over 289M in all, all four tiles whole; 15 process rows beside three rows of three numbers, with 2.98 W from the system power that this Mac reports. After the order and the edge changed, the wall shows the load, temperatures and fan, and traffic each in a row, and the process box and the Codex panel end in the same column, with whole names such as `Codex (Aperitif Renderer)`. With the total big again, the wall dropped Claude's tokens tile: `295M` takes 15 cells and the check took 14 for every tile, though the last one gets 15; it now checks each tile's own width, and the preview at 120×32 shows all four. The wall then showed Claude's `325M` over `1.3M out`; its 5h window had just reset and `claude -p /usage` reported only the week, so both panels had three tiles, half the width each, and the process box followed at 60 columns. With memory pressure in load colors, the wall shows 59% and the RAM box's graph in green, and Claude's four tiles again (5h 2%, `332M`). Not by hand: a Mac without a system power reading, where the chip's is shown, and power in kW.
