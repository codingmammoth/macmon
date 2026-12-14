Done: 2026-12-14, PR #17

# Wall: the cage temperature and RAM numbers

The server cage beside the office wall has no active cooling. A PCsensor TEMPer1 USB thermometer hangs at the top of it, and the wall should show its temperature. The `now` panel has no free tile on the wall, so memory pressure leaves it for the RAM box, which shows RAM usage, swap and the pressure in digits.

## Behavior

### USB thermometer

- The sampler reads a PCsensor TEMPer1 (USB `0c45:7401`, its vendor HID interface on usage page `0xFF00`) through IOHID, without root: a report `01 80 33 01 00 00 00 00` out, the answer `80 02 hi lo …` back on the sampler's run loop within 500 ms, `hi lo` a signed 16-bit value in 1/256 °C.
- `temp.usb_temp` in JSON, `macmon_usb_temp_celsius` in Prometheus and a line in `macmon debug`: `null`, and left out of Prometheus, without a thermometer.
- Without one, the sampler looks again every 10 s. One that is unplugged or doesn't answer is closed and looked for again 10 s later, so a silent one holds up a sample at most every 10 s.
- macOS opens it only for the user at the Mac: the wall's macmon, run over SSH as another user, reads `null`.

### Sharing

- `macmon agents` reads the thermometer too and writes the reading into `/Users/Shared/macmon/agents.json` as `usb_temp`, left out without one.
- A TUI that can't read the thermometer shows the file's reading, unless the file is more than a minute old.

### Numbers panel (`now`)

- An `air °C` tile after `SSD °C`: whole degrees over a gauge, yellow from 35 °C and red from 40 °C, for a closed cage without fans.
- Once the thermometer was read, its tile stays: `air °C · no data` with a dim `?` over an empty gauge while there is no reading (unplugged, silent, or the shared file a minute old). A macmon that never read one shows no tile.
- A row each when they fit: the load (`CPU %`, `power W`, `fan krpm`), the temperatures (`CPU °C`, `SSD °C`, `air °C`), the traffic (`net ↓ Mbps`, `net ↑ Mbps`, `disk MB/s`). With fewer rows, in order as before, the fan after the temperatures.
- The `mem pressure %` tile leaves the panel for the RAM box.

### RAM box

- With the numbers panel on screen: `RAM %` (in the text color, as macOS fills the RAM by design), `swap GB` and `pressure %` (in load colors) in digits across the top of the box. Without the panel, its title and graph as before.
- With room for the graph under them, tiles as in the panel. Lower (the wall: 3 rows inside), the digits alone, their labels on the top border, `pressure %` as `pressure` when narrow: big digits with the swap in whole GB, or small ones (sextants, 2 cells a digit) with the swap's decimals while a value is too wide for big ones (`100`). Without room for either, the title and graph.

Compatibility: JSON gets `temp.usb_temp` and Prometheus `macmon_usb_temp_celsius`. The library's `TempMetrics` gets a public field, `usb_temp`, which breaks code that builds that struct field by field. The shared file gets `usb_temp`. No config change. Every TUI user with the numbers panel sees the RAM digits and the rows by kind.

## Decisions

- In the sampler rather than a separate tool: JSON, Prometheus and the TUI get it alike.
- The TEMPer1 only, by USB ID and usage page: the model at hand. Other TEMPer models answer in other formats.
- Shared through `macmon agents`, as the agents' files: macOS opens a HID device only for the user at the Mac (or root), and the wall's user is another one, over SSH.
- The pressure into the RAM box rather than dropping the disk tile, the other candidate: RAM, swap and pressure read together.
- Big digits, small ones only at 100: small digits throughout were tried on the wall and read worse than the big ones of the rest of the screen.
- `air °C` rather than `cage °C`: the thermometer can hang anywhere.
- Yellow from 35 °C and red from 40 °C: the cage reads 31 to 32 °C at rest.
- `?` for a thermometer gone missing rather than no tile, as the agent panels do: a blank spot is easy to miss, and red would read as a temperature.

## Checklist

- [x] Read the TEMPer1 in the sampler: JSON, Prometheus, `macmon debug`
- [x] Share the reading through `macmon agents`, the TUI's fallback
- [x] RAM, swap and pressure in the RAM box; the pressure tile out of the panel
- [x] The `air °C` tile and its colors, a row per kind
- [x] Readme
- [x] By hand: the wall at 120×32 in foot

## Result

Two PRs: #16 reads the thermometer in the sampler (190 production lines), #17 shares it and shows it with the RAM digits (170 on top).

By hand on the Mac mini M1 with macOS 27.2 and a TEMPer1 at the top of the cage. `macmon pipe` as the user at the Mac read 31.2 to 32.3 °C, all 50 samples at 200 ms answered, in 10.2 s; a separate reader agreed to 0.1 °C. The wall's macmon, run as another user over SSH, read nothing, the same build in the same minute; with `macmon agents` sharing the reading it showed `air °C` at 32. On the wall at 120×32 in foot with `{"show_agents": true, "proc_rows": 15, "show_power": false}`: the RAM box at `77 18 52` in big digits under `RAM %`, `swap GB` and `pressure`; the `now` panel in three rows: CPU, power and fan; CPU 45, SSD 39 and air 32 °C; the traffic. Small digits throughout were tried first (`79 17.7 54`) and read worse; with RAM at 100% they show `100 1.00 54` in the tests. Not by hand: a value of 100 on the wall, unplugging and plugging the thermometer back in, other TEMPer models.
