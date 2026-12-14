//! The agent panels of another user: `macmon agents` runs as the user whose agents they are,
//! reads them every few seconds and Claude's plan usage every few minutes, and writes them to a
//! file any user can read. A macmon without agent homes of its own, such as that of a wall screen
//! signed in as another user, shows that file. Session names and directories stay out of it. The
//! file also carries the reading of a USB thermometer, which only the user at the Mac can open.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use std::{env, fs, thread};

use macmon::sources::UsbThermometer;
use serde::{Deserialize, Serialize};

use super::{Limit, Report, readers, unix_secs, usage};
use crate::serve::escape_xml;

/// Where `macmon agents` writes and the panels read.
pub(crate) const SHARED_FILE: &str = "/Users/Shared/macmon/agents.json";
const WRITE_EVERY: Duration = Duration::from_secs(2);
const USAGE_EVERY: Duration = Duration::from_secs(300);
/// A file older than this is from a helper that stopped.
const STALE_SECS: i64 = 60;
/// Claude usage older than this is from checks that fail: three missed.
const USAGE_MAX_AGE: i64 = 900;
const LABEL: &str = "com.macmon.agents";

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Shared {
  /// Unix seconds of the write.
  at: i64,
  reports: Vec<Report>,
  /// Air temperature of a USB thermometer in Celsius, without one left out.
  #[serde(skip_serializing_if = "Option::is_none")]
  usb_temp: Option<f32>,
}

type Usage = Arc<Mutex<Option<(Vec<Limit>, i64)>>>;

/// Writes the reports of this user's agents to `out` every few seconds, or once, with Claude's
/// usage from `claude` and the temperature of a USB thermometer.
pub(crate) fn run(claude: &str, out: &Path, once: bool) -> Result<(), String> {
  let (mut codex, mut claude_home) = readers();
  if codex.is_none() && claude_home.is_none() {
    return Err("no Codex or Claude Code home found".into());
  }
  let usage = Usage::default();
  let mut thermometer = UsbThermometer::new();
  if claude_home.is_some() {
    check_usage(claude.to_string(), Arc::clone(&usage), once);
  }
  loop {
    let now = unix_secs(SystemTime::now());
    let mut reports: Vec<Report> =
      codex.as_mut().map(|codex| codex.read(now)).into_iter().collect();
    if let Some(claude_home) = claude_home.as_mut() {
      let mut report = claude_home.read(now);
      if let Some((limits, at)) = usage.lock().ok().and_then(|usage| usage.clone()) {
        (report.limits, report.limits_at) = (limits, Some(at));
      }
      reports.push(report);
    }
    for agent in reports.iter_mut().flat_map(|report| report.agents.iter_mut()) {
      (agent.name, agent.cwd) = Default::default();
    }
    write(out, &Shared { at: now, reports, usb_temp: thermometer.read() })?;
    if once {
      return Ok(());
    }
    thread::sleep(WRITE_EVERY);
  }
}

/// Checks Claude's usage now, then every few minutes on a thread unless `once`.
fn check_usage(claude: String, usage: Usage, once: bool) {
  let check = move || {
    match usage::fetch(&claude) {
      Ok(limits) => {
        if let Ok(mut usage) = usage.lock() {
          *usage = Some((limits, unix_secs(SystemTime::now())));
        }
      }
      Err(e) => eprintln!("macmon agents: {e}"),
    }
    !once
  };
  if once {
    check();
  } else {
    thread::spawn(move || {
      while check() {
        thread::sleep(USAGE_EVERY);
      }
    });
  }
}

/// Writes through a temporary file, so a reader never sees half of it, readable by every user.
fn write(out: &Path, shared: &Shared) -> Result<(), String> {
  let text = serde_json::to_vec(shared).map_err(|e| e.to_string())?;
  let write = || -> std::io::Result<()> {
    if let Some(dir) = out.parent() {
      fs::create_dir_all(dir)?;
      let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o755));
    }
    let tmp = out.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o644))?;
    fs::rename(&tmp, out)
  };
  write().map_err(|e| format!("cannot write {}: {e}", out.display()))
}

/// The reports in the shared file, for a macmon without agent homes: stale when the helper
/// stopped writing, both tools stale without a file.
pub(crate) fn read(path: &Path, now: i64) -> Vec<Report> {
  let shared = fs::read(path).ok().and_then(|text| serde_json::from_slice::<Shared>(&text).ok());
  let stale = shared.as_ref().is_none_or(|shared| now - shared.at > STALE_SECS);
  let mut reports = shared.map(|shared| shared.reports).unwrap_or_default();
  if reports.is_empty() {
    reports = ["Codex", "Claude"].map(|tool| Report { tool, ..Report::default() }).into();
  }
  for report in &mut reports {
    report.stale = stale;
    drop_old_usage(report, now);
  }
  reports
}

/// Claude's usage in the shared file, for the panel of the user the helper runs as.
pub(crate) fn claude_limits(path: &Path, now: i64) -> Option<(Vec<Limit>, i64)> {
  let shared: Shared = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
  let mut report = shared.reports.into_iter().find(|report| report.tool == "Claude")?;
  drop_old_usage(&mut report, now);
  let fresh = now - shared.at <= STALE_SECS && !report.limits.is_empty();
  fresh.then_some((report.limits, report.limits_at?))
}

/// The USB thermometer's reading in the shared file, for a macmon whose user can't open the
/// thermometer: None when the helper stopped writing.
pub(crate) fn usb_temp(path: &Path, now: i64) -> Option<f32> {
  let shared: Shared = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
  shared.usb_temp.filter(|_| now - shared.at <= STALE_SECS)
}

/// Claude usage from checks that stopped working is left out.
fn drop_old_usage(report: &mut Report, now: i64) {
  if report.tool == "Claude" && report.limits_at.is_none_or(|at| now - at > USAGE_MAX_AGE) {
    report.limits.clear();
  }
}

// MARK: launchd

fn plist_path(home: &str) -> String {
  format!("{home}/Library/LaunchAgents/{LABEL}.plist")
}

/// Runs `bin agents` at login and keeps it running, errors to `log`.
fn plist_text(bin: &str, claude: &str, out: &Path, log: &str) -> String {
  let mut args = vec![bin, "agents", "--claude", claude];
  let out = out.to_string_lossy();
  if out != SHARED_FILE {
    args.extend(["--out", &out]);
  }
  let args: String =
    args.iter().map(|arg| format!("    <string>{}</string>\n", escape_xml(arg))).collect();
  let log = escape_xml(log);
  format!(
    r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
{args}  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#
  )
}

/// `name` on `PATH`, as launchd's short `PATH` won't find it.
fn find_command(name: &str) -> Option<PathBuf> {
  if name.contains('/') {
    return Some(PathBuf::from(name));
  }
  let paths = env::var_os("PATH")?;
  env::split_paths(&paths).map(|dir| dir.join(name)).find(|path| path.is_file())
}

/// A LaunchAgent that runs `macmon agents` as this user from login on.
pub(crate) fn install(claude: &str, out: &Path) -> Result<(), String> {
  if unsafe { libc::geteuid() } == 0 {
    return Err("run without sudo: the helper reads your agents as you".into());
  }
  let claude = find_command(claude).ok_or(format!("{claude} not found, pass --claude"))?;
  let bin = env::current_exe().map_err(|e| e.to_string())?;
  let home = env::var("HOME").map_err(|_| "no HOME")?;
  let log = format!("{home}/Library/Logs/macmon-agents.log");
  let plist = plist_text(&bin.to_string_lossy(), &claude.to_string_lossy(), out, &log);

  uninstall_quietly(&home);
  let path = plist_path(&home);
  let write = || -> std::io::Result<()> {
    fs::create_dir_all(format!("{home}/Library/LaunchAgents"))?;
    fs::write(&path, plist)?;
    Command::new("launchctl").args(["load", &path]).status().map(drop)
  };
  write().map_err(|e| format!("cannot install {path}: {e}"))?;
  eprintln!("macmon agents installed: {path}");
  eprintln!("writes {}, errors go to {log}", out.display());
  Ok(())
}

pub(crate) fn uninstall() -> Result<(), String> {
  let home = env::var("HOME").map_err(|_| "no HOME")?;
  match uninstall_quietly(&home) {
    true => eprintln!("macmon agents uninstalled"),
    false => eprintln!("macmon agents wasn't installed"),
  }
  Ok(())
}

/// Stops the agent, loaded at login or over SSH, and removes its plist: whether there was one.
fn uninstall_quietly(home: &str) -> bool {
  let uid = unsafe { libc::getuid() };
  for domain in ["gui", "user"] {
    let target = format!("{domain}/{uid}/{LABEL}");
    let _ = Command::new("launchctl").args(["bootout", &target]).output();
  }
  fs::remove_file(plist_path(home)).is_ok()
}

#[cfg(test)]
mod tests {
  use std::path::Path;

  use super::{SHARED_FILE, Shared, claude_limits, plist_text, read, usb_temp, write};
  use crate::agents::{Agent, Limit, Report, Tokens};

  #[test]
  fn the_shared_file_is_read_back_stale_once_the_helper_stops() {
    let dir = std::env::temp_dir().join(format!("macmon-share-{}", std::process::id()));
    let path = dir.join("agents.json");
    let limit = Limit { window_min: 300, used_pct: 15.0, resets_at: 20_000 };
    let agent = Agent { running: true, since: 9_000, ..Agent::default() };
    let claude = Report {
      tool: "Claude",
      agents: vec![agent],
      tokens: Tokens { total: 5, output: 1 },
      limits: vec![limit.clone()],
      limits_at: Some(9_500),
      ..Report::default()
    };
    let codex = Report { tool: "Codex", limits_at: Some(1), ..Report::default() };
    let shared =
      Shared { at: 10_000, reports: vec![codex.clone(), claude.clone()], usb_temp: None };
    write(&path, &shared).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("usb_temp"));
    assert_eq!(usb_temp(&path, 10_030), None);
    write(&path, &Shared { usb_temp: Some(31.25), ..shared }).unwrap();

    assert_eq!(read(&path, 10_030), [codex.clone(), claude.clone()]);
    assert_eq!(claude_limits(&path, 10_030), Some((vec![limit], 9_500)));
    assert_eq!(usb_temp(&path, 10_030), Some(31.25));
    // the helper stopped a minute ago: stale, and Claude's usage is older than 15 minutes
    let reports = read(&path, 10_500);
    assert!(reports.iter().all(|report| report.stale));
    assert!(reports[1].limits.is_empty() && reports[0].limits_at == Some(1));
    assert_eq!(claude_limits(&path, 10_500), None);
    assert_eq!(usb_temp(&path, 10_500), None);

    // no file: both tools, stale
    std::fs::remove_dir_all(&dir).unwrap();
    let tools: Vec<_> = read(&path, 0).iter().map(|report| (report.tool, report.stale)).collect();
    assert_eq!(tools, [("Codex", true), ("Claude", true)]);
  }

  #[test]
  fn the_launch_agent_runs_the_helper_with_claude() {
    let plist =
      plist_text("/opt/mac&mon", "/opt/homebrew/bin/claude", Path::new(SHARED_FILE), "/l");
    assert!(plist.contains("<string>/opt/mac&amp;mon</string>\n    <string>agents</string>\n"));
    assert!(plist.contains(
      "<string>--claude</string>\n    <string>/opt/homebrew/bin/claude</string>\n  </array>"
    ));
    let other = plist_text("m", "c", Path::new("/tmp/a.json"), "/l");
    assert!(other.contains("<string>--out</string>\n    <string>/tmp/a.json</string>"));
  }
}
