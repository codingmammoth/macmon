//! Codex: a rollout file per thread in `sessions/YYYY/MM/DD/`, appended while the thread works,
//! the thread names in `session_index.jsonl`, and the plan limits in its `token_count` events.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{
  Agent, Limit, Report, Tail, Tokens, day_start, first_line, has, home_dir, iso_secs, last_part,
  title_case, unix_secs,
};
use crate::procs::{bsd_info, c_chars_to_string, list_pids};

/// Bytes read from the end of a rollout not changed today: enough for its state.
const TAIL_BYTES: u64 = 512 << 10;
/// An open turn whose file is untouched this long ended without a word (Codex quit or crashed).
const STALE_SECS: i64 = 2 * 3600;
/// Idle threads shown: those written to this recently.
const IDLE_SECS: i64 = 3600;
/// Rollouts untouched this long are left alone.
const RECENT_SECS: i64 = 24 * 3600;

#[derive(Debug, Default)]
struct Thread {
  tail: Tail,
  id: String,
  cwd: String,
  subagent: bool,
  /// A turn started and hasn't ended.
  open: bool,
  since: i64,
  mtime: i64,
  /// Today's tokens from `token_usage_record` lines (`records` when the file has them), else
  /// from `token_count` events, which can repeat a response.
  tokens: Tokens,
  counted: Tokens,
  records: bool,
}

impl Thread {
  fn new(path: &Path, today: bool) -> Self {
    let line = first_line(path, 1 << 20).unwrap_or_default();
    let meta: Value = serde_json::from_slice(&line).unwrap_or_default();
    let meta = &meta["payload"];
    let len = fs::metadata(path).map_or(0, |m| m.len());
    Self {
      tail: if today { Tail::default() } else { Tail::from_end(len, TAIL_BYTES) },
      id: meta["id"].as_str().unwrap_or_default().into(),
      cwd: meta["cwd"].as_str().unwrap_or_default().into(),
      subagent: meta["source"].is_object(),
      ..Self::default()
    }
  }

  fn line(&mut self, line: &[u8], day: &str, limits: &mut Option<(String, Value)>) {
    // the event types come before the payload; long lines are mostly payload
    let head = &line[..line.len().min(200)];
    let events: [&[u8]; 4] =
      [b"\"token_usage_record\"", b"\"token_count\"", b"\"task_", b"aborted\""];
    if !events.iter().any(|event| has(head, event)) {
      return;
    }
    let Ok(event) = serde_json::from_slice::<Value>(line) else { return };
    let (at, payload) = (event["timestamp"].as_str().unwrap_or_default(), &event["payload"]);
    let today = at >= day;
    let add = |tokens: &mut Tokens, usage: &Value| {
      let n = |key| usage[key].as_u64().unwrap_or(0);
      tokens.add(n("total_tokens"), n("output_tokens"));
    };

    match (event["type"].as_str(), payload["type"].as_str()) {
      (Some("token_usage_record"), _) => {
        self.records = true;
        if today {
          add(&mut self.tokens, &payload["usage"]);
        }
      }
      (Some("event_msg"), Some("token_count")) => {
        if today {
          add(&mut self.counted, &payload["info"]["last_token_usage"]);
        }
        let newer = limits.as_ref().is_none_or(|(last, _)| at > last.as_str());
        if !payload["rate_limits"].is_null() && newer {
          *limits = Some((at.into(), payload["rate_limits"].clone()));
        }
      }
      (Some("event_msg"), Some(kind @ ("task_started" | "task_complete" | "turn_aborted"))) => {
        self.open = kind == "task_started";
        let key = if self.open { "started_at" } else { "completed_at" };
        self.since = payload[key].as_i64().or_else(|| iso_secs(at)).unwrap_or(self.mtime);
      }
      _ => {}
    }
  }

  fn today(&self) -> Tokens {
    if self.records { self.tokens } else { self.counted }
  }
}

#[derive(Debug, Default)]
pub(crate) struct Codex {
  home: PathBuf,
  threads: HashMap<PathBuf, Thread>,
  index: Tail,
  names: HashMap<String, String>,
  day: String,
  /// The newest `rate_limits` and the timestamp of its event.
  limits: Option<(String, Value)>,
}

impl Codex {
  /// `$CODEX_HOME`, else `~/.codex`, if it exists.
  pub(crate) fn find() -> Option<Self> {
    Some(Self { home: home_dir("CODEX_HOME", ".codex")?, ..Self::default() })
  }

  pub(crate) fn read(&mut self, now: i64) -> Report {
    self.report(now, codex_runs)
  }

  /// The report at `now`; `codex_runs` says whether a Codex process runs.
  fn report(&mut self, now: i64, codex_runs: impl Fn() -> bool) -> Report {
    let Self { home, threads, index, names, day, limits } = self;
    let (midnight, today) = day_start(now);
    if *day != today {
      *day = today;
      threads.values_mut().for_each(|t| (t.tokens, t.counted) = Default::default());
    }

    let _ = index.read(&home.join("session_index.jsonl"), |line| {
      let Ok(entry) = serde_json::from_slice::<Value>(line) else { return };
      if let (Some(id), Some(name)) = (entry["id"].as_str(), entry["thread_name"].as_str()) {
        names.insert(id.into(), name.into());
      }
    });

    let paths = rollouts(&home.join("sessions"));
    threads.retain(|path, _| paths.contains(path));
    for path in paths {
      let modified = fs::metadata(&path).and_then(|m| m.modified());
      let Ok(mtime) = modified.map(unix_secs) else { continue };
      if !threads.contains_key(&path) && now - mtime > RECENT_SECS {
        continue;
      }
      let thread =
        threads.entry(path.clone()).or_insert_with(|| Thread::new(&path, mtime >= midnight));
      thread.mtime = mtime;
      let mut tail = std::mem::take(&mut thread.tail);
      let _ = tail.read(&path, |line| thread.line(line, day, limits));
      thread.tail = tail;
    }

    let recent = |t: &Thread| t.open && now - t.mtime < STALE_SECS;
    let codex_runs = threads.values().any(recent) && codex_runs();
    let mut report = Report { tool: "Codex", home: home.clone(), ..Report::default() };
    for thread in threads.values() {
      let today = thread.today();
      report.tokens.add(today.total, today.output);
      let running = codex_runs && recent(thread);
      if thread.subagent {
        report.subagents += usize::from(running);
      } else if running || now - thread.mtime < IDLE_SECS {
        let name = names.get(&thread.id).cloned();
        let name = name.unwrap_or_else(|| last_part(&thread.cwd));
        let since = if thread.since > 0 { thread.since } else { thread.mtime };
        report.agents.push(Agent { name, cwd: thread.cwd.clone(), running, since });
      }
    }
    report.sort_agents();

    if let Some((at, limits)) = limits {
      report.plan = limits["plan_type"].as_str().map(title_case);
      report.limits_at = iso_secs(at);
      for window in [&limits["primary"], &limits["secondary"]] {
        let minutes = window["window_minutes"].as_u64().and_then(|m| u32::try_from(m).ok());
        let (used, resets) = (window["used_percent"].as_f64(), window["resets_at"].as_i64());
        if let (Some(window_min), Some(used), Some(resets_at)) = (minutes, used, resets) {
          report.limits.push(Limit { window_min, used_pct: used as f32, resets_at });
        }
      }
      let credits = &limits["credits"];
      if credits["has_credits"] == true && credits["unlimited"] != true {
        report.credits = credits["balance"].as_str().and_then(|b| b.parse().ok());
      }
    }
    report
  }
}

/// `sessions/YYYY/MM/DD/rollout-*.jsonl`.
fn rollouts(sessions: &Path) -> Vec<PathBuf> {
  let mut paths = vec![sessions.to_path_buf()];
  for _ in 0..4 {
    let entries = paths.iter().flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten());
    paths = entries.map(|entry| entry.path()).collect();
  }
  let rollout = |name: &str| name.starts_with("rollout-") && name.ends_with(".jsonl");
  paths.retain(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(rollout));
  paths
}

/// Whether a process named `codex` of this user runs: the CLI, or the app server of the app.
fn codex_runs() -> bool {
  let mut pids = vec![];
  list_pids(&mut pids);
  let codex = |pid| bsd_info(pid).is_some_and(|info| c_chars_to_string(&info.pbi_comm) == "codex");
  pids.into_iter().any(codex)
}

#[cfg(test)]
mod tests {
  use std::fs;

  use super::Codex;

  /// A Codex home with one finished thread, one running thread and a running subagent, in the
  /// event format of Codex 0.174.
  #[test]
  fn threads_tokens_and_limits_come_from_the_rollouts() {
    let home = std::env::temp_dir().join(format!("macmon-codex-{}", std::process::id()));
    let day = home.join("sessions/2026/12/07");
    fs::create_dir_all(&day).unwrap();
    let meta = |id: &str, source: &str| {
      format!(
        r#"{{"timestamp":"2026-12-07T08:00:00.000Z","type":"session_meta","payload":{{"id":"{id}","cwd":"/Users/me/{id}","source":{source}}}}}"#
      )
    };
    let event = |at: &str, payload: &str| {
      format!(r#"{{"timestamp":"{at}","type":"event_msg","payload":{payload}}}"#)
    };
    let usage = |at: &str, total: u64| {
      format!(
        r#"{{"timestamp":"{at}","type":"token_usage_record","payload":{{"usage":{{"total_tokens":{total},"output_tokens":10}}}}}}"#
      )
    };
    let limits = r#"{"type":"token_count","info":null,"rate_limits":{"plan_type":"pro","primary":{"used_percent":34.0,"window_minutes":10080,"resets_at":1796893144},"secondary":null,"credits":{"has_credits":true,"unlimited":false,"balance":"62500.0"}}}"#;
    let done = [
      meta("done", r#""vscode""#),
      event("2026-12-07T09:00:00.000Z", r#"{"type":"task_started","started_at":1796634000}"#),
      usage("9999-01-01T00:00:01.000Z", 1000),
      event("9999-01-01T00:00:02.000Z", limits),
      event("2026-12-07T09:00:03.000Z", r#"{"type":"task_complete","completed_at":1796634003}"#),
    ];
    let busy = [
      meta("busy", r#""cli""#),
      event("2026-12-07T09:10:00.000Z", r#"{"type":"task_started","started_at":1796634600}"#),
      usage("2000-01-01T00:00:01.000Z", 500),
    ];
    let sub = [
      meta("sub", r#"{"subagent":{"other":"guardian"}}"#),
      event("2026-12-07T09:11:00.000Z", r#"{"type":"task_started","started_at":1796634660}"#),
    ];
    for (name, lines) in [("done", &done[..]), ("busy", &busy[..]), ("sub", &sub[..])] {
      fs::write(day.join(format!("rollout-{name}.jsonl")), lines.join("\n") + "\n").unwrap();
    }
    fs::write(home.join("session_index.jsonl"), "{\"id\":\"done\",\"thread_name\":\"Fix it\"}\n")
      .unwrap();

    // with a `codex` process the open turns run: the subagent is counted, not listed; the index
    // names a thread, the others go by their directory
    let now = super::unix_secs(std::time::SystemTime::now());
    let mut codex = Codex { home: home.clone(), ..Codex::default() };
    let report = codex.report(now, || true);
    let rows = |report: &super::Report| {
      report.agents.iter().map(|a| (a.name.clone(), a.running, a.since)).collect::<Vec<_>>()
    };
    assert_eq!(
      rows(&report),
      [("busy".into(), true, 1796634600), ("Fix it".into(), false, 1796634003)]
    );
    assert_eq!(report.subagents, 1);
    // today's tokens: only the record of today, once each read
    assert_eq!((report.tokens.total, report.tokens.output), (1000, 10));
    assert_eq!(codex.report(now, || true).tokens.total, 1000);
    // without one, a turn left open ran in a Codex that is gone
    let report = codex.report(now, || false);
    assert_eq!(rows(&report)[0], ("busy".into(), false, 1796634600));
    assert_eq!(report.subagents, 0);
    assert_eq!(report.plan.as_deref(), Some("Pro"));
    assert_eq!(report.limits.len(), 1);
    assert_eq!((report.limits[0].label(), report.limits[0].used_pct), ("week".into(), 34.0));
    assert_eq!(report.credits, Some(62500.0));
    fs::remove_dir_all(&home).unwrap();
  }
}
