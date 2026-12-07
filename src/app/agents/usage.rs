//! Claude plan usage, which Claude Code keeps on Anthropic's side: `claude -p /usage` as the
//! signed-in user, without a model request. `macmon agents` runs it every few minutes.

use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Limit, iso_secs};

/// A `claude` run that takes longer is stopped.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The 5h and week limits of `claude -p /usage`, which needs no model request.
pub(crate) fn fetch(claude: &str) -> Result<Vec<Limit>, String> {
  let args = ["-p", "/usage", "--output-format", "stream-json", "--verbose"];
  let mut command = Command::new(claude);
  // the terminal's sign-in, not that of a Claude Code session this runs in
  for (key, _) in std::env::vars_os() {
    if key.to_str().is_some_and(|key| key.starts_with("CLAUDE") || key.starts_with("ANTHROPIC")) {
      command.env_remove(key);
    }
  }
  let mut child = command
    .args(args)
    .arg("--no-session-persistence")
    .current_dir(std::env::temp_dir())
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .map_err(|e| format!("cannot run {claude}: {e}"))?;

  // read on a thread, so a full pipe can't block the wait
  let mut stdout = child.stdout.take().ok_or("no output")?;
  let reader = thread::spawn(move || {
    let mut text = String::new();
    stdout.read_to_string(&mut text).map(|_| text)
  });
  let start = Instant::now();
  while child.try_wait().map_err(|e| e.to_string())?.is_none() {
    if start.elapsed() > TIMEOUT {
      let _ = child.kill();
      let _ = child.wait();
      return Err(format!("{claude} took longer than {}s", TIMEOUT.as_secs()));
    }
    thread::sleep(Duration::from_millis(100));
  }
  let text = reader.join().map_err(|_| "reader panicked")?.map_err(|e| e.to_string())?;
  parse(&text).ok_or_else(|| "no usage in the output: is Claude Code signed in?".into())
}

/// The session and all-models week rows of the `usage_report` in stream-json `text`.
fn parse(text: &str) -> Option<Vec<Limit>> {
  let report = text.lines().find_map(|line| {
    let entry = serde_json::from_str::<Value>(line).ok()?;
    entry.get("usage_report").cloned()
  })?;
  let rows = report["rate_limits"]["limits"].as_array()?;
  let limit = |row: &Value| {
    let window_min = match row["kind"].as_str()? {
      "session" => 300,
      "weekly_all" => 10080,
      _ => return None,
    };
    let used_pct = row["percent"].as_f64()? as f32;
    Some(Limit { window_min, used_pct, resets_at: iso_secs(row["resets_at"].as_str()?)? })
  };
  Some(rows.iter().filter_map(limit).collect())
}

#[cfg(test)]
mod tests {
  use super::parse;
  use crate::agents::Limit;

  #[test]
  fn the_5h_and_week_rows_are_parsed() {
    let output = [
      r#"{"type":"system","subtype":"init"}"#,
      r#"{"type":"assistant","usage_report":{"rate_limits":{"limits":[{"kind":"session","percent":14,"resets_at":"2026-12-07T20:00:00.136168+00:00"},{"kind":"weekly_all","percent":8,"resets_at":"2026-12-11T14:00:00+00:00"},{"kind":"weekly_scoped","percent":0,"resets_at":"2026-12-11T14:00:00+00:00"}]}}}"#,
      r#"{"type":"result","subtype":"success"}"#,
    ];
    let five_hours = Limit { window_min: 300, used_pct: 14.0, resets_at: 1_796_673_600 };
    let week = Limit { window_min: 10080, used_pct: 8.0, resets_at: 1_796_997_600 };
    assert_eq!(parse(&output.join("\n")), Some(vec![five_hours, week]));
    assert_eq!(parse(r#"{"type":"result","is_error":true}"#), None);
  }
}
