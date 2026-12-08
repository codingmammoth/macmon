//! Codex and Claude Code agents on this Mac, read from the files the tools write in the user's
//! home: which agents work, today's tokens and the plan limits. The files are only read.
//!
//! The formats are internal to the tools and change with their updates: every field is optional,
//! and what doesn't parse is left out rather than shown as zero.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::mem;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize};

pub(crate) mod claude;
pub(crate) mod codex;
pub(crate) mod share;
pub(crate) mod usage;

/// One agent session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Agent {
  pub(crate) name: String,
  pub(crate) cwd: String,
  pub(crate) running: bool,
  /// Unix seconds of its last change between running and idle.
  pub(crate) since: i64,
}

/// A plan limit: the share of a window used and when the window starts again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Limit {
  pub(crate) window_min: u32,
  pub(crate) used_pct: f32,
  pub(crate) resets_at: i64,
}

impl Limit {
  /// The share used at `now`: 0 once the window has started again.
  pub(crate) fn used_at(&self, now: i64) -> f32 {
    if now >= self.resets_at { 0.0 } else { self.used_pct }
  }

  /// The share used at the reset at the pace so far: the share used over the share of the window
  /// passed, which counts as at least a tenth, so the first minutes don't jump.
  pub(crate) fn pace_at(&self, now: i64) -> f32 {
    let window = i64::from(self.window_min) * 60;
    let passed = (window - (self.resets_at - now)).clamp(window / 10, window);
    if passed <= 0 { 0.0 } else { self.used_at(now) * window as f32 / passed as f32 }
  }

  /// `5h`, `week`, or the window in days, hours or minutes.
  pub(crate) fn label(&self) -> String {
    match self.window_min {
      10080 => "week".into(),
      m if m % 1440 == 0 => format!("{}d", m / 1440),
      m if m % 60 == 0 => format!("{}h", m / 60),
      m => format!("{m}m"),
    }
  }
}

/// Tokens of today: every token of every request, cached input included, and the output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Tokens {
  pub(crate) total: u64,
  pub(crate) output: u64,
}

impl Tokens {
  fn add(&mut self, total: u64, output: u64) {
    self.total += total;
    self.output += output;
  }
}

/// What one tool's panel shows. The shared file of `macmon agents` holds these.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Report {
  #[serde(deserialize_with = "tool_name")]
  pub(crate) tool: ToolName,
  #[serde(skip)]
  pub(crate) home: PathBuf,
  pub(crate) plan: Option<String>,
  /// Running agents first, then idle ones, the latest change first.
  pub(crate) agents: Vec<Agent>,
  /// Running subagents, which have no row of their own.
  pub(crate) subagents: usize,
  pub(crate) tokens: Tokens,
  pub(crate) limits: Vec<Limit>,
  /// Unix seconds of the event the limits come from.
  pub(crate) limits_at: Option<i64>,
  pub(crate) credits: Option<f64>,
  /// From a shared file the helper stopped writing: the numbers are unknown.
  #[serde(skip)]
  pub(crate) stale: bool,
}

/// A name behind an alias, which serde doesn't take as borrowed from the file it reads.
pub(crate) type ToolName = &'static str;

/// `Codex` or `Claude`, the tools there are readers for; `?` for another.
fn tool_name<'de, D: Deserializer<'de>>(de: D) -> Result<ToolName, D::Error> {
  let name = String::deserialize(de)?;
  Ok(["Codex", "Claude"].into_iter().find(|tool| *tool == name).unwrap_or("?"))
}

impl Report {
  fn sort_agents(&mut self) {
    self.agents.sort_by_key(|agent| (!agent.running, -agent.since));
  }

  pub(crate) fn running(&self) -> usize {
    self.agents.iter().filter(|agent| agent.running).count()
  }
}

/// The readers of the tools whose home exists, Codex first.
pub(crate) fn readers() -> (Option<codex::Codex>, Option<claude::Claude>) {
  (codex::Codex::find(), claude::Claude::find())
}

/// `$var`, else `name` in the home directory.
fn home_dir(var: &str, name: &str) -> Option<PathBuf> {
  let dir = match std::env::var_os(var) {
    Some(dir) => PathBuf::from(dir),
    None => Path::new(&std::env::var_os("HOME")?).join(name),
  };
  dir.is_dir().then_some(dir)
}

/// A file read as it grows: each call gives the complete lines appended since the last one.
#[derive(Debug, Default)]
pub(crate) struct Tail {
  offset: u64,
  /// The start of a line that had no end yet.
  partial: Vec<u8>,
  /// The first line read is the end of a line cut by `from_end`.
  skip: bool,
}

impl Tail {
  /// Starts at most `max` bytes before the end of a file `len` bytes long, at the next line.
  fn from_end(len: u64, max: u64) -> Self {
    let offset = len.saturating_sub(max);
    Self { offset, skip: offset > 0, ..Self::default() }
  }

  /// Calls `line` with each complete line appended to `path` since the last read. A file that
  /// shrank is read again from its start.
  fn read(&mut self, path: &Path, mut line: impl FnMut(&[u8])) -> io::Result<()> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    if len < self.offset {
      *self = Self::default();
    }
    file.seek(SeekFrom::Start(self.offset))?;

    let mut reader = BufReader::new(file.take(len - self.offset));
    let mut buf = mem::take(&mut self.partial);
    loop {
      let read = reader.read_until(b'\n', &mut buf)?;
      self.offset += read as u64;
      if read == 0 || buf.last() != Some(&b'\n') {
        break;
      }
      if !mem::take(&mut self.skip) {
        line(&buf);
      }
      buf.clear();
    }
    self.partial = buf;
    Ok(())
  }
}

/// The first line of `path`, if it is shorter than `max` bytes.
fn first_line(path: &Path, max: u64) -> Option<Vec<u8>> {
  let mut line = vec![];
  BufReader::new(File::open(path).ok()?.take(max)).read_until(b'\n', &mut line).ok()?;
  line.ends_with(b"\n").then_some(line)
}

/// Whether `text` holds `pattern`.
fn has(text: &[u8], pattern: &[u8]) -> bool {
  text.windows(pattern.len()).any(|window| window == pattern)
}

pub(crate) fn unix_secs(time: SystemTime) -> i64 {
  time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn local_tm(secs: i64) -> libc::tm {
  let mut tm: libc::tm = unsafe { mem::zeroed() };
  unsafe { libc::localtime_r(&secs, &mut tm) };
  tm
}

/// Local midnight before `now`: Unix seconds, and UTC ISO 8601 (`2026-12-06T23:00:00`), after
/// which event timestamps of the same form sort.
fn day_start(now: i64) -> (i64, String) {
  let mut tm = local_tm(now);
  (tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_isdst) = (0, 0, 0, -1);
  let midnight = unsafe { libc::mktime(&mut tm) };
  let mut utc: libc::tm = unsafe { mem::zeroed() };
  unsafe { libc::gmtime_r(&midnight, &mut utc) };
  let date = (utc.tm_year + 1900, utc.tm_mon + 1, utc.tm_mday);
  let iso = format!(
    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
    date.0, date.1, date.2, utc.tm_hour, utc.tm_min, utc.tm_sec
  );
  (midnight, iso)
}

/// Unix seconds of a UTC ISO 8601 time, `2026-12-07T17:04:23.702Z`.
fn iso_secs(at: &str) -> Option<i64> {
  let num = |from: usize, to: usize| at.get(from..to)?.parse::<i32>().ok();
  let mut tm: libc::tm = unsafe { mem::zeroed() };
  (tm.tm_year, tm.tm_mon, tm.tm_mday) = (num(0, 4)? - 1900, num(5, 7)? - 1, num(8, 10)?);
  (tm.tm_hour, tm.tm_min, tm.tm_sec) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
  Some(unsafe { libc::timegm(&mut tm) })
}

/// `max_5x` as `Max 5x`.
fn title_case(name: &str) -> String {
  let words = name.split('_').filter(|word| !word.is_empty());
  let title = |word: &str| {
    let mut chars = word.chars();
    chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect::<String>()
  };
  words.map(title).collect::<Vec<_>>().join(" ")
}

/// The last part of a path, `macmon` for `/Users/me/macmon`.
fn last_part(path: &str) -> String {
  path.rsplit('/').find(|part| !part.is_empty()).unwrap_or(path).to_string()
}

/// Local time of `at` seen at `now`: `09:59` within a day, else `Thu 09:59`.
pub(crate) fn clock(at: i64, now: i64) -> String {
  const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  let tm = local_tm(at);
  let time = format!("{:02}:{:02}", tm.tm_hour, tm.tm_min);
  if (at - now).abs() < 86_400 {
    time
  } else {
    format!("{} {time}", DAYS[tm.tm_wday.rem_euclid(7) as usize])
  }
}

/// `45s`, `5m`, `2h10m` or `3d04h`.
pub(crate) fn duration(secs: i64) -> String {
  let secs = secs.max(0);
  if secs < 60 {
    format!("{secs}s")
  } else if secs < 3600 {
    format!("{}m", secs / 60)
  } else if secs < 86_400 {
    format!("{}h{:02}m", secs / 3600, secs % 3600 / 60)
  } else {
    format!("{}d{:02}h", secs / 86_400, secs % 86_400 / 3600)
  }
}

/// `950`, `14.4k`, `691k`, `11.6M`, `1.2B`: one decimal under 100.
pub(crate) fn count(n: u64) -> String {
  if n < 1_000 {
    return n.to_string();
  }
  let units = [(1e9, "B"), (1e6, "M"), (1e3, "k")];
  let (scale, unit) = units.into_iter().find(|&(scale, _)| n as f64 >= scale).unwrap_or(units[2]);
  let value = n as f64 / scale;
  if value < 99.95 { format!("{value:.1}{unit}") } else { format!("{value:.0}{unit}") }
}

/// The `Agents` section of `macmon debug`: counts and totals, no session names or directories.
pub(crate) fn print_debug() {
  let now = unix_secs(SystemTime::now());
  let (codex, claude) = readers();
  let reports = [codex.map(|mut c| c.read(now)), claude.map(|mut c| c.read(now))];
  println!("\nAgents:");
  for report in reports.iter().flatten() {
    let idle = report.agents.len() - report.running();
    let plan = report.plan.as_deref().unwrap_or("-");
    println!("  {} ({}), plan {plan}", report.tool, report.home.display());
    println!(
      "    running {}, idle {idle}, running subagents {}",
      report.running(),
      report.subagents
    );
    println!("    today {} tokens, {} out", report.tokens.total, report.tokens.output);
    for limit in &report.limits {
      let resets = clock(limit.resets_at, now);
      println!("    {} {:.0}% used, resets {resets}", limit.label(), limit.used_at(now));
    }
    if let Some(at) = report.limits_at {
      println!("    limits from {} ago", duration(now - at));
    }
    if let Some(credits) = report.credits {
      println!("    credits {credits:.0}");
    }
  }
  if reports.iter().all(Option::is_none) {
    println!("  no Codex or Claude Code home found");
  }
  let shared = std::fs::metadata(share::SHARED_FILE).and_then(|meta| meta.modified());
  match shared {
    Ok(at) => println!("  {} written {} ago", share::SHARED_FILE, duration(now - unix_secs(at))),
    Err(_) => println!("  no {}: `macmon agents` doesn't run", share::SHARED_FILE),
  }
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::io::Write;

  use super::{Limit, Tail, count, duration};

  #[test]
  fn tail_gives_complete_lines_once() {
    let path = std::env::temp_dir().join(format!("macmon-tail-{}", std::process::id()));
    let mut file = fs::File::create(&path).unwrap();
    let mut tail = Tail::default();
    let read = |tail: &mut Tail| {
      let mut lines = vec![];
      tail.read(&path, |line| lines.push(String::from_utf8_lossy(line).into_owned())).unwrap();
      lines
    };

    file.write_all(b"one\ntw").unwrap();
    assert_eq!(read(&mut tail), ["one\n"]);
    file.write_all(b"o\nthree\n").unwrap();
    assert_eq!(read(&mut tail), ["two\n", "three\n"]);
    assert!(read(&mut tail).is_empty());

    // from the end: the cut line is dropped
    let mut end = Tail::from_end(14, 7);
    assert_eq!(read(&mut end), ["three\n"]);

    // a file that shrank is read again
    fs::write(&path, b"new\n").unwrap();
    assert_eq!(read(&mut tail), ["new\n"]);
    fs::remove_file(&path).unwrap();
  }

  #[test]
  fn numbers_and_durations_read_short() {
    let counts = [(950, "950"), (14_432, "14.4k"), (691_045, "691k"), (11_586_798, "11.6M")];
    for (n, text) in counts.into_iter().chain([(200_557_166, "201M"), (1_234_567_890, "1.2B")]) {
      assert_eq!(count(n), text);
    }
    for (secs, text) in [(-5, "0s"), (45, "45s"), (300, "5m"), (7800, "2h10m"), (273_600, "3d04h")]
    {
      assert_eq!(duration(secs), text);
    }
  }

  #[test]
  fn limits_name_their_window_and_reset() {
    let limit = |window_min| Limit { window_min, used_pct: 34.0, resets_at: 100 };
    let labels: Vec<String> = [300, 10080, 2880, 90].map(|m| limit(m).label()).into();
    assert_eq!(labels, ["5h", "week", "2d", "90m"]);
    assert_eq!((limit(300).used_at(99), limit(300).used_at(100)), (34.0, 0.0));
  }

  #[test]
  fn paces_project_the_share_used_to_the_reset() {
    let week =
      |used_pct, left_min: i64| Limit { window_min: 10080, used_pct, resets_at: left_min * 60 };
    // a day into the week, halfway, a minute in (a tenth counts), at the reset
    let paces =
      [week(50.0, 8640), week(40.0, 5040), week(5.0, 10079), week(90.0, 0)].map(|l| l.pace_at(0));
    assert_eq!(paces, [350.0, 80.0, 50.0, 0.0]);
    assert_eq!(Limit { window_min: 0, used_pct: 10.0, resets_at: 1 }.pace_at(0), 0.0);
  }
}
