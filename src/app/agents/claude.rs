//! Claude Code: a file per running process in `sessions/<pid>.json` with its status, a transcript
//! per session in `projects/<project>/<session>.jsonl`, and the plan in `.claude.json`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use super::{
  Agent, Report, Tail, Tokens, day_start, has, home_dir, last_part, share, title_case, unix_secs,
};
use crate::procs::{bsd_info, c_chars_to_string};

#[derive(Debug, Default)]
pub(crate) struct Claude {
  home: PathBuf,
  /// `.claude.json`: next to the home, or in it with `CLAUDE_CONFIG_DIR`.
  state: PathBuf,
  transcripts: HashMap<PathBuf, Tail>,
  /// Messages counted today: each content block of a message repeats its usage.
  seen: HashSet<String>,
  tokens: Tokens,
  day: String,
  /// The plan and the time `.claude.json` had when it was read.
  plan: (Option<SystemTime>, Option<String>),
  /// The file of `macmon agents`, with the plan usage.
  shared: PathBuf,
}

impl Claude {
  /// `$CLAUDE_CONFIG_DIR`, else `~/.claude`, if it exists.
  pub(crate) fn find() -> Option<Self> {
    let home = home_dir("CLAUDE_CONFIG_DIR", ".claude")?;
    let state = match std::env::var_os("CLAUDE_CONFIG_DIR") {
      Some(_) => home.join(".claude.json"),
      None => home.with_file_name(".claude.json"),
    };
    Some(Self { home, state, shared: share::SHARED_FILE.into(), ..Self::default() })
  }

  pub(crate) fn read(&mut self, now: i64) -> Report {
    let Self { home, state, transcripts, seen, tokens, day, plan, shared } = self;
    let (midnight, today) = day_start(now);
    if *day != today {
      (*day, *tokens) = (today, Tokens::default());
      seen.clear();
    }

    for path in transcript_paths(&home.join("projects")) {
      let modified = fs::metadata(&path).and_then(|m| m.modified());
      if !transcripts.contains_key(&path) && modified.ok().is_none_or(|m| unix_secs(m) < midnight) {
        continue;
      }
      let tail = transcripts.entry(path.clone()).or_default();
      let _ = tail.read(&path, |line| count(line, day, seen, tokens));
    }

    let modified = fs::metadata(&*state).and_then(|m| m.modified()).ok();
    if modified != plan.0 {
      *plan = (modified, read_plan(state));
    }

    let agents = sessions(&home.join("sessions"));
    let mut report = Report { tool: "Claude", home: home.clone(), agents, ..Report::default() };
    (report.plan, report.tokens) = (plan.1.clone(), *tokens);
    if let Some((limits, at)) = share::claude_limits(shared, now) {
      (report.limits, report.limits_at) = (limits, Some(at));
    }
    report.sort_agents();
    report
  }
}

/// Adds the usage of an assistant message of today, once per message.
fn count(line: &[u8], day: &str, seen: &mut HashSet<String>, tokens: &mut Tokens) {
  if !has(line, b"\"usage\"") {
    return;
  }
  let Ok(entry) = serde_json::from_slice::<Value>(line) else { return };
  let today = entry["timestamp"].as_str().is_some_and(|at| at >= day);
  let (message, usage) = (&entry["message"], &entry["message"]["usage"]);
  let Some(id) = message["id"].as_str() else { return };
  if entry["type"] != "assistant" || !today || !seen.insert(id.into()) {
    return;
  }
  let n = |key| usage[key].as_u64().unwrap_or(0);
  let input = n("input_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens");
  tokens.add(input + n("output_tokens"), n("output_tokens"));
}

/// `projects/*/*.jsonl` and the subagent transcripts in `projects/*/*/subagents/`.
fn transcript_paths(projects: &Path) -> Vec<PathBuf> {
  let list = |dir: &Path| {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).collect::<Vec<_>>()
  };
  let mut paths = vec![];
  for path in list(projects).iter().flat_map(|project| list(project)) {
    if path.is_dir() {
      paths.extend(list(&path.join("subagents")));
    } else {
      paths.push(path);
    }
  }
  paths.retain(|path| path.extension().is_some_and(|ext| ext == "jsonl"));
  paths
}

/// The sessions of running Claude Code processes. A file whose process is gone, or whose pid
/// now belongs to a process started after the session, is left out, and so is the `claude -p
/// /usage` that `macmon agents` runs.
fn sessions(dir: &Path) -> Vec<Agent> {
  let session = |path: PathBuf| -> Option<Agent> {
    if path.extension()? != "json" {
      return None;
    }
    let session: Value = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    let started = session["startedAt"].as_i64()? / 1000;
    let process = bsd_info(i32::try_from(session["pid"].as_i64()?).ok()?)?;
    let parent = bsd_info(process.pbi_ppid as i32).map(|info| c_chars_to_string(&info.pbi_comm));
    if process.pbi_start_tvsec as i64 > started + 1 || parent.as_deref() == Some("macmon") {
      return None;
    }
    let cwd = session["cwd"].as_str().unwrap_or_default().to_string();
    Some(Agent {
      name: session["name"].as_str().map_or_else(|| last_part(&cwd), str::to_string),
      running: session["status"] == "busy",
      since: session["statusUpdatedAt"].as_i64().map_or(started, |ms| ms / 1000),
      cwd,
    })
  };
  let entries = fs::read_dir(dir).into_iter().flatten().flatten();
  entries.filter_map(|entry| session(entry.path())).collect()
}

/// The plan of the signed-in account: its rate limit tier, `default_claude_max_5x` as `Max 5x`.
fn read_plan(state: &Path) -> Option<String> {
  let state: Value = serde_json::from_slice(&fs::read(state).ok()?).ok()?;
  let account = &state["oauthAccount"];
  let tier = account["userRateLimitTier"].as_str();
  let tier = tier.or_else(|| account["organizationRateLimitTier"].as_str())?;
  Some(title_case(tier.trim_start_matches("default_claude_")))
}

#[cfg(test)]
mod tests {
  use std::fs;

  use super::Claude;

  /// A Claude home with this test process as a busy session, a session of a gone process, and a
  /// transcript with a message of today in two content blocks and one of another day.
  #[test]
  fn sessions_tokens_and_plan_come_from_the_home() {
    let root = std::env::temp_dir().join(format!("macmon-claude-{}", std::process::id()));
    let home = root.join(".claude");
    fs::create_dir_all(home.join("sessions")).unwrap();
    fs::create_dir_all(home.join("projects/-Users-me-app")).unwrap();

    let pid = std::process::id();
    let now = super::unix_secs(std::time::SystemTime::now());
    let session = |pid: u32, status: &str| {
      format!(
        r#"{{"pid":{pid},"startedAt":{},"cwd":"/Users/me/app","name":"Review","status":"{status}","statusUpdatedAt":1796660000000}}"#,
        now * 1000
      )
    };
    fs::write(home.join(format!("sessions/{pid}.json")), session(pid, "busy")).unwrap();
    fs::write(home.join("sessions/999999.json"), session(999_999, "idle")).unwrap();
    fs::write(home.join("sessions/1.key"), "not read").unwrap();

    let message = |at: &str, id: &str| {
      format!(
        r#"{{"type":"assistant","timestamp":"{at}","message":{{"id":"{id}","usage":{{"input_tokens":2,"cache_creation_input_tokens":100,"cache_read_input_tokens":1000,"output_tokens":50}}}}}}"#
      )
    };
    let lines = [
      message("9999-01-01T00:00:00Z", "a"),
      message("9999-01-01T00:00:00Z", "a"),
      message("2000-01-01T00:00:00Z", "b"),
    ];
    fs::write(home.join("projects/-Users-me-app/s.jsonl"), lines.join("\n") + "\n").unwrap();
    fs::write(
      root.join(".claude.json"),
      r#"{"oauthAccount":{"organizationRateLimitTier":"default_claude_max_5x"}}"#,
    )
    .unwrap();

    let mut claude =
      Claude { home: home.clone(), state: root.join(".claude.json"), ..Claude::default() };
    let report = claude.read(now);
    let rows: Vec<_> =
      report.agents.iter().map(|a| (a.name.as_str(), a.running, a.since)).collect();
    assert_eq!(rows, [("Review", true, 1796660000)]);
    assert_eq!((report.tokens.total, report.tokens.output), (1152, 50));
    assert_eq!(report.plan.as_deref(), Some("Max 5x"));
    // read again: nothing new is counted
    assert_eq!(claude.read(now).tokens.total, 1152);
    fs::remove_dir_all(&root).unwrap();
  }
}
