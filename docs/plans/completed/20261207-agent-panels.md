Done: 2026-12-07, PR #7

# Codex and Claude panels

On a Mac where Codex and Claude Code agents work, the TUI shows one panel per tool between the metric boxes and the process list: how many agents run, the plan limits (5h and week) and today's tokens, in digits big enough to read across a room. The target is a screen that shows `macmon` all day, such as an office wall display fed over SSH, so the panels need no keys. A setting caps the process list (the top 10), so the panels and the graphs get the room.

The wall display may log in as another macOS user than the one whose agents work, and that user can't read the agents' files, use their Claude login or see their processes. So `macmon agents`, a helper that runs as the agents' user, writes what the panels show to a file every user can read, and a macmon without agent homes of its own shows that file.

macmon only reads the tools' files and never writes in their homes. It has no credentials and makes no network call itself: Claude's usage comes from Claude Code's own `/usage` command, which the helper runs. No new dependency.

## Behavior

### Process rows

- `proc_rows` in `~/.config/macmon.json`: the most process rows shown. `0`, the default, fills the screen as today. With a cap the process box is only as tall as its rows and the metrics box takes the rest of the height.
- Set in the file only, no key: a wall display keeps one layout.

### Panels

- `a` shows and hides the agent panels, saved as `show_agents` (default `false`, so nothing changes for anyone else). With it on there is a panel for each tool whose home exists: `$CODEX_HOME` or `~/.codex`, `$CLAUDE_CONFIG_DIR` or `~/.claude`, Codex first. Without either home, the panels of the shared file (see below).
- The panels sit between the metrics box and the process box: side by side when each gets at least 60 columns, stacked otherwise, 7 rows tall. The rows come from an uncapped process list first, else from the metrics box, which never goes below its minimum.
- Top border: the tool and its plan on the left (`Codex · Pro`, `Claude · Max 5x`), the counts on the right (`2 running · 3 idle`, `· 1 subagents`).
- Big view, with room: tiles side by side, each a small label, a value in 3-row digits (half blocks, theme colors) and a line under it.
  - Agents: `1/3`, running of all, green while any runs; a dot per agent under it.
  - A tile per limit window: `34%` in the theme gradient, the label `week · Thu 09:59` (window and reset, local time), a gauge under it. A window whose reset time has passed reads 0%.
  - Tokens today: `12M`, at most three digits and a unit, with the output tokens under it (`18.4k out`). The first tile dropped when the digits don't fit.
  - No session names, directories or ages: they don't read from a distance.
- Text view, when the big one doesn't fit: the limit line (`week ███░░░░░░░ 34% · resets Thu 09:59`), `today 11.6M tokens · 14k out`, then a row per agent (`●` running or `○` idle, since when, name, directory cut from the left), at most 5, then `+N more`.
- Unknown is `?`, never a 0 or a guess:
  - Claude's 5h and week tiles while there is no usage from the helper, or it is older than 15 minutes (three missed checks).
  - Every number of a panel from a shared file the helper stopped writing (older than a minute), with `helper not running` in the top border.
- Codex agents: threads that run, and idle threads active in the last hour. Codex has no process per thread, so an older idle thread can't be told apart from a closed one. Claude agents: every live Claude process, as each is an open session.

### Sources

Codex (`$CODEX_HOME`, default `~/.codex`):

- `sessions/YYYY/MM/DD/rollout-*.jsonl`, one file per thread, appended while it works. The first line, `session_meta`, has `id`, `cwd` and `source` (an object with `subagent` for subagents).
- A thread runs when its last turn event is `task_started`, with no `task_complete` or `turn_aborted` after it, a process named `codex` of the user runs, and the file changed in the last 2 hours. Otherwise it is idle since its last event.
- Names: `session_index.jsonl` (`id`, `thread_name`; the last line of an id wins), else the last part of `cwd`.
- Tokens: `token_usage_record` lines (`usage`, a unique `response_id`) since local midnight. Files without them (older Codex versions) use `info.last_token_usage` of `token_count` events, which can count a response twice.
- Limits: `rate_limits` of the newest `token_count` event over all files: `plan_type`, `primary` and `secondary` (`used_percent`, `window_minutes`, `resets_at`), `credits`. As fresh as the last Codex turn on this Mac.
- Not read: `state_5.sqlite` (needs SQLite) and `auth.json`.

Claude Code (`$CLAUDE_CONFIG_DIR`, default `~/.claude`):

- `sessions/<pid>.json`, one file per running process: `pid`, `status` (`busy`, `idle`), `statusUpdatedAt`, `name`, `cwd`, `startedAt`. A file whose pid is gone, or whose pid now belongs to a process started later, is skipped, and so is the `claude` that `macmon agents` runs (its parent is `macmon`). The `.key` files next to them are never opened.
- Tokens: `message.usage` of the `assistant` lines of `projects/*/*.jsonl` and `projects/*/*/subagents/*.jsonl`, once per `message.id` (the content blocks of one message repeat its usage), since local midnight.
- Plan: `oauthAccount.organizationRateLimitTier` of `~/.claude.json` (`userRateLimitTier` when set): `default_claude_max_5x` reads `Max 5x`. Nothing else of that file is used.
- Usage: not on disk; Claude Code asks Anthropic. `claude -p /usage --output-format stream-json --verbose --no-session-persistence` prints it without a model request, about 1 s: the `usage_report.rate_limits.limits` rows of kind `session` (5h) and `weekly_all` (week), with `percent` and `resets_at`. Needs the terminal Claude Code signed in (`claude auth login`): the desktop app keeps its own login. Run by the helper with the `CLAUDE*` and `ANTHROPIC*` variables of a Claude Code session it may run in removed, so it uses the terminal's login.

### Sharing with another user: `macmon agents`

- Runs as the agents' user and every 2 s writes the reports of both tools to `/Users/Shared/macmon/agents.json` (`--out` for another file), through a temporary file and a rename, mode `0644` in a `0755` directory: `{"at": <unix s>, "reports": [...]}`. Session names and directories are left out, as every user of the Mac can read the file.
- Checks Claude's usage at start and every 5 minutes on its own thread; a failed check is reported on stderr and keeps the last usage, which the panels drop after 15 minutes.
- `--install` writes `~/Library/LaunchAgents/com.macmon.agents.plist` (run at load, kept alive, `claude` resolved to its full path for launchd's short `PATH`, stderr to `~/Library/Logs/macmon-agents.log`) and loads it, no sudo; `--uninstall` removes it. `--once` writes once and exits.
- The TUI of the agents' own user reads its homes as before and takes only Claude's usage from the file. A TUI without Codex and Claude Code homes reads the whole file.

### Reading

- A thread reads the sources every 2 s, whatever the TUI interval, and sends the result to the TUI as an event. It runs only while the panels are on.
- Files are read incrementally: per file, the offset read so far, so only appended bytes are parsed. Lines are matched by substring before JSON parsing. A line cut at the end of a read waits for the next read.
- Only files changed in the last 24 hours are opened. At start, files changed today are read from the start, for today's tokens; older ones only in their last 512 KiB, for their state. A full read of a busy day (170 MB) takes about 0.7 s.
- Local midnight resets the token sums.

### `macmon debug`

- An `Agents` section after the current output: per tool its home, the number of running and idle agents, today's tokens and the limits, and the age of the shared file, to check what the panels see. No session names or directories: debug output goes into issues.

Compatibility: two new config fields, `show_agents` and `proc_rows`; released versions ignore them and drop them when they save. A new command, `macmon agents`. JSON, Prometheus and the library API don't change, and all of it is CLI code behind the `app` feature.

## Decisions

- Local files over APIs for agents and tokens. Codex's % comes from its files, as fresh as its last turn.
- Claude's % through Claude Code's own `/usage` command, not its usage endpoint: macmon never handles a token, and Claude Code renews its login. Its `usage_report` is internal and may change; a change shows `?`, not a wrong number. Pulling the desktop app's login out of its encrypted storage is out.
- A helper running as the agents' user, because the wall's user can't read their files, login or processes. Long-running rather than run every 5 minutes by launchd: the running count stays seconds fresh and reads stay incremental.
- One shared file in `/Users/Shared/macmon`, the same path for every user, so the wall needs no setting. Only counts, tokens, plans and limits go in it.
- Big digits and few numbers for a distant screen; the text rows stay for small panels.
- No SQLite. Codex's `state_5.sqlite` has the same threads, but `rusqlite` would be a new dependency, and the rollout files and `session_index.jsonl` have what the panels need.
- A panel per tool, not one combined: the person asked for it, and the tools count different things (Codex threads behind one app-server, Claude processes).
- One key and detected tools, instead of a setting per tool: nothing changes for users without agents.
- The formats are internal, undocumented and change with updates: every field is optional, unknown events and values are skipped. Tests use made-up fixture lines, never real transcripts.

## PRs

About 1,450 production lines in all, more than the ~200 per PR of `AGENTS.md`: the person chose these 6 PRs at natural seams over ~9 at artificial ones. Each builds and works on its own; they stack, each on the previous branch. Sizes from `scripts/loc.py`, `src/app/agents/` included:

1. `feat: cap the process rows` (~45): `proc_rows`, the layout, the readme, and this plan.
2. `feat: read Codex agents and usage` (~500): `src/app/agents/mod.rs` (types, incremental reading, time helpers), `codex.rs` and the `macmon debug` section.
3. `feat: read Claude agents and tokens` (~140): `src/app/agents/claude.rs` and its debug lines.
4. `feat: agent panels` (~210): the reader thread, layout, text view, `a`, help and readme.
5. `feat: big digits in the agent panels` (~150): the tiles and the font.
6. `feat: share agents with macmon agents` (~400): the helper, the shared file, `?` and `helper not running`, Claude's usage through `/usage`, `--install`; moves this plan to `completed/`.

## Checklist

- [x] PR 1: `proc_rows` in the config and the layout; layout tests with and without a cap at 80x24 and in a large window; readme.
- [x] PR 2: Codex reader: running, idle and stale threads, subagents, names, tokens since midnight, limits and credits, a reset window, incremental reads and cut lines; tests on fixture files; `macmon debug` section.
- [x] PR 3: Claude reader: live sessions and pid reuse, `busy` / `idle` and any other status the files show (check one while a permission prompt is open), tokens once per message id, plan tier, subagent transcripts; tests on fixture files; debug lines.
- [x] PR 4: reader thread every 2 s while the panels are on; panels in the layout (side by side, stacked, hidden); text rows; `a` and `show_agents`; help and readme; render tests at 80x24, 120x40 and 200x60.
- [x] PR 5: tiles and 3-row digits; tokens dropped first; text view when they don't fit; tests.
- [x] PR 6: `macmon agents` (file, permissions, names left out, usage thread, `--once`), `--install` / `--uninstall`; the TUI reading the file without homes; `?` and `helper not running`; Claude's usage in the own user's TUI; tests; readme.
- [x] `make check`, `make test` and `make loc REF=origin/main` for each PR.
- [ ] By hand on M-series / macOS 27.2: a Codex turn while it runs and after; a Codex subagent; a busy and an idle Claude session; the helper as a LaunchAgent after a login; the wall's TUI as another user over SSH, with the helper running and stopped; macmon's CPU use with the panels on and off.

## Result

Six stacked PRs, #2 to #7, of 24, 479, 146, 242, 150 and 405 production lines: about 1,450. The panels sit side by side from 40 columns each instead of 60, enough for the big digits: stacked in a 100-column terminal, Claude's panel had no rows left.

By hand on M-series / macOS 27.2: the panels with this Mac's Codex and Claude Code agents, in the big and the text view; `macmon agents --install` as a LaunchAgent (the file every 2 s, Claude's usage every 5 minutes, an empty log, about 0% CPU); a TUI without agent homes showing the file; `?` and `helper not running` once the helper stopped, and back when it ran again; the wall display, another macOS user logged in over SSH from a Linux box with its key's forced command pointed at the new build, showing the file's panels in big digits and the top 10 processes at 1–2% CPU. Not by hand: the wall with the helper stopped, a Codex subagent, a Claude session at a permission prompt, and macmon's CPU use with the panels off.

## Later, separate plans

- Xcode Cloud and other CI: a generic panel from a JSON file written by a separate script, for example one that polls the App Store Connect API for build runs. No API key or request signing in macmon.
- Agent power: CPU and power of each agent's process tree, the builds and tests it starts included, from the process sampler. Needs the parent pid in `ProcInfo`.
- Waiting for you: highlight agents that wait for an approval, if the files show it.
- Tokens per minute as a graph, and the panel values in `serve` for Grafana.
