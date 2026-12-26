use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use objc2_foundation::{NSCalendar, NSDate};

pub const UNLIMITED: i64 = -1;
pub const FOREVER: u64 = u64::MAX;
const AGENT_LABEL: &str = "com.pawse.app";
const MAX_WORK_MIN: u64 = 24 * 60;
const MAX_BREAK_MIN: u64 = 120;
const MAX_SKIP_AFTER_SECS: u64 = 3600;
const MAX_SKIPS: i64 = 100;
const MAX_SNOOZE_SECS: u64 = 24 * 3600;
const MAX_AWAKE_SECS: u64 = 24 * 3600;
const MAX_AWAKE_MIN: i64 = 24 * 60;
const MAX_BREAKS_TODAY: u64 = 100;

#[derive(Debug, PartialEq, Eq)]
pub struct Config {
    pub work_min: u64,
    pub break_min: u64,
    pub skip_after_secs: u64,
    pub max_skips: i64,
    pub skips_used: u64,
    pub last_skip: u64,
    pub snooze_until: u64,
    pub background: Option<PathBuf>,
    pub message: String,
    pub pause_in_calls: bool,
    pub call_exits_break: bool,
    /// Natural breaks: a long absence from the machine counts as a break
    /// taken, and the work interval restarts instead of firing the overlay.
    pub natural_breaks: bool,
    /// Breaks completed today, plus the timestamp of the latest one
    /// (used for the day rollover, like the skip budget).
    pub breaks_today: u64,
    pub last_break: u64,
    /// Keep-awake (Caffeine-style): 0 = off, FOREVER = until turned off,
    /// otherwise the Unix time at which the assertion should be dropped.
    pub awake_until: u64,
    /// The option chosen in the menu/Settings (minutes, -1 = until turned
    /// off), kept so the UI can show the active choice while it counts down.
    pub awake_choice: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            work_min: 40,
            break_min: 10,
            skip_after_secs: 30,
            max_skips: 2,
            skips_used: 0,
            last_skip: 0,
            snooze_until: 0,
            background: None,
            message: "Time for a break 🐶".into(),
            pause_in_calls: true,
            call_exits_break: true,
            natural_breaks: true,
            breaks_today: 0,
            last_break: 0,
            awake_until: 0,
            awake_choice: 0,
        }
    }
}

impl Config {
    pub fn load() -> Option<Self> {
        let text = fs::read_to_string(config_path()).ok()?;
        Some(Self::parse(&text))
    }

    /// Parse the flat `key=value` file, ignoring unknown keys and clamping
    /// every value into range so a hand-edited file can never break the app.
    pub fn parse(text: &str) -> Self {
        let mut c = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            let num = v.parse::<u64>().ok();
            match (k.trim(), num) {
                ("work_minutes", Some(n)) => c.work_min = n.clamp(1, MAX_WORK_MIN),
                ("break_minutes", Some(n)) => c.break_min = n.clamp(1, MAX_BREAK_MIN),
                ("skip_after_seconds", Some(n)) => c.skip_after_secs = n.min(MAX_SKIP_AFTER_SECS),
                ("max_skips_per_day", _) => {
                    if let Ok(n) = v.parse::<i64>() {
                        c.max_skips = if n < 0 { UNLIMITED } else { n.min(MAX_SKIPS) };
                    }
                }
                ("skips_used", Some(n)) => c.skips_used = n.min(MAX_SKIPS as u64),
                ("last_skip", Some(n)) => c.last_skip = n,
                ("snooze_until", Some(n)) => {
                    let valid = n == FOREVER || n <= now_secs() + MAX_SNOOZE_SECS;
                    c.snooze_until = if valid { n } else { 0 };
                }
                ("background", _) if !v.is_empty() => c.background = Some(PathBuf::from(v)),
                ("message", _) if !v.is_empty() => c.message = v.to_string(),
                ("pause_in_calls", Some(n)) => c.pause_in_calls = n != 0,
                ("call_exits_break", Some(n)) => c.call_exits_break = n != 0,
                ("natural_breaks", Some(n)) => c.natural_breaks = n != 0,
                ("breaks_today", Some(n)) => c.breaks_today = n.min(MAX_BREAKS_TODAY),
                ("last_break", Some(n)) => c.last_break = n,
                ("awake_until", Some(n)) => {
                    let valid = n == FOREVER || n <= now_secs() + MAX_AWAKE_SECS;
                    c.awake_until = if n > 0 && valid { n } else { 0 };
                }
                ("awake_choice", _) => {
                    if let Ok(n) = v.parse::<i64>() {
                        c.awake_choice = if n < 0 { -1 } else { n.min(MAX_AWAKE_MIN) };
                    }
                }
                _ => {}
            }
        }
        let now = now_secs();
        if c.awake_until != FOREVER && c.awake_until <= now {
            c.awake_until = 0;
        }
        if c.awake_until == 0 {
            c.awake_choice = 0;
        } else if c.awake_until == FOREVER {
            c.awake_choice = -1;
        } else if c.awake_choice <= 0 {
            // Only the deadline was set (hand-edited file): show the time left.
            c.awake_choice = (c.awake_until - now).div_ceil(60).max(1) as i64;
        }
        c
    }

    pub fn save(&self) {
        if let Err(e) = self.write_file() {
            eprintln!("pawse: could not save {}: {e}", config_path().display());
        }
    }

    /// Serialise to the flat `key=value` format; separate from `save` so it
    /// can be unit-tested without touching the real config file.
    pub fn to_text(&self) -> String {
        let background = self
            .background
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!(
            "work_minutes={}\nbreak_minutes={}\nskip_after_seconds={}\nmax_skips_per_day={}\n\
             skips_used={}\nlast_skip={}\nsnooze_until={}\nbackground={}\nmessage={}\n\
             pause_in_calls={}\ncall_exits_break={}\nnatural_breaks={}\nbreaks_today={}\n\
             last_break={}\nawake_until={}\nawake_choice={}\n",
            self.work_min,
            self.break_min,
            self.skip_after_secs,
            self.max_skips,
            self.skips_used,
            self.last_skip,
            self.snooze_until,
            background,
            self.message.replace('\n', " "),
            self.pause_in_calls as u8,
            self.call_exits_break as u8,
            self.natural_breaks as u8,
            self.breaks_today,
            self.last_break,
            self.awake_until,
            self.awake_choice,
        )
    }

    fn write_file(&self) -> io::Result<()> {
        fs::create_dir_all(support_dir())?;
        let tmp = config_path().with_extension("tmp");
        fs::write(&tmp, self.to_text())?;
        fs::rename(tmp, config_path())
    }

    pub fn skips_left(&self) -> Option<u64> {
        if self.max_skips == UNLIMITED {
            return None;
        }
        let used = if is_today(self.last_skip) {
            self.skips_used
        } else {
            0
        };
        Some((self.max_skips.max(0) as u64).saturating_sub(used))
    }

    pub fn skips_used_today(&self) -> u64 {
        if is_today(self.last_skip) {
            self.skips_used
        } else {
            0
        }
    }

    pub fn register_skip(&mut self) {
        self.skips_used = self.skips_used_today() + 1;
        self.last_skip = now_secs();
    }

    /// Breaks completed today (resets at the day rollover).
    pub fn breaks_today_count(&self) -> u64 {
        if is_today(self.last_break) {
            self.breaks_today
        } else {
            0
        }
    }

    /// Record one fully completed break.
    pub fn record_break(&mut self) {
        self.breaks_today = self.breaks_today_count() + 1;
        self.last_break = now_secs();
    }

    /// Forget today's skip usage.
    pub fn reset_skips(&mut self) {
        self.skips_used = 0;
        self.last_skip = 0;
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_today(secs: u64) -> bool {
    secs != 0
        && NSCalendar::currentCalendar()
            .isDateInToday(&NSDate::dateWithTimeIntervalSince1970(secs as f64))
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into()))
}

fn support_dir() -> PathBuf {
    home().join("Library/Application Support/Pawse")
}

fn config_path() -> PathBuf {
    support_dir().join("config")
}

fn launch_agent_path() -> PathBuf {
    home().join(format!("Library/LaunchAgents/{AGENT_LABEL}.plist"))
}

pub fn launch_at_login() -> bool {
    launch_agent_path().exists()
}

pub fn set_launch_at_login(enabled: bool) {
    let path = launch_agent_path();
    if !enabled {
        let _ = fs::remove_file(path);
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let _ = fs::create_dir_all(path.parent().unwrap());
    let _ = fs::write(
        path,
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{AGENT_LABEL}</string>
    <key>ProgramArguments</key><array><string>{}</string></array>
    <key>RunAtLoad</key><true/>
    <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#,
            exe.to_string_lossy()
        ),
    );
}

pub struct AlreadyRunning;

pub fn instance_lock() -> Result<Option<File>, AlreadyRunning> {
    let _ = fs::create_dir_all(support_dir());
    let Ok(file) = File::create(support_dir().join("instance.lock")) else {
        return Ok(None);
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Err(AlreadyRunning),
        Err(_) => Ok(None),
    }
}

pub fn running_from_bundle() -> bool {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_from_empty_file() {
        let c = Config::parse("");
        assert_eq!(c, Config::default());
    }

    #[test]
    fn unknown_keys_and_garbage_are_ignored() {
        let c = Config::parse("nonsense\nno_equals_sign\nwork_minutes=not_a_number\nfoo=1");
        assert_eq!(c, Config::default());
    }

    #[test]
    fn values_are_clamped() {
        let c = Config::parse("work_minutes=0\nbreak_minutes=99999\nskip_after_seconds=999999\n");
        assert_eq!(c.work_min, 1);
        assert_eq!(c.break_min, MAX_BREAK_MIN);
        assert_eq!(c.skip_after_secs, MAX_SKIP_AFTER_SECS);
    }

    #[test]
    fn negative_skips_means_unlimited() {
        let c = Config::parse("max_skips_per_day=-1\n");
        assert_eq!(c.max_skips, UNLIMITED);
        assert_eq!(c.skips_left(), None);
    }

    #[test]
    fn skip_budget_rolls_over_at_midnight() {
        // Yesterday's usage does not count today.
        let mut c = Config {
            max_skips: 2,
            skips_used: 2,
            last_skip: now_secs().saturating_sub(2 * 24 * 3600),
            ..Default::default()
        };
        assert_eq!(c.skips_left(), Some(2));
        assert_eq!(c.skips_used_today(), 0);
        // Today's usage does.
        c.last_skip = now_secs();
        assert_eq!(c.skips_left(), Some(0));
        assert_eq!(c.skips_used_today(), 2);
        c.register_skip();
        assert_eq!(c.skips_used_today(), 3); // over budget is still recorded
    }

    #[test]
    fn snooze_in_the_far_future_is_rejected() {
        let c = Config::parse(&format!(
            "snooze_until={}\n",
            now_secs() + MAX_SNOOZE_SECS + 3600
        ));
        assert_eq!(c.snooze_until, 0);
        let ok = Config::parse(&format!("snooze_until={}\n", now_secs() + 60));
        assert_eq!(ok.snooze_until, now_secs() + 60);
        assert_eq!(
            Config::parse(&format!("snooze_until={FOREVER}\n")).snooze_until,
            FOREVER
        );
    }

    #[test]
    fn message_newlines_are_stripped() {
        let c = Config::parse("message=hello\nworld\n");
        assert_eq!(c.message, "hello");
        let c = Config::parse("message=\n");
        assert_eq!(c.message, Config::default().message);
    }

    #[test]
    fn roundtrip_preserves_every_field() {
        let c = Config {
            work_min: 25,
            break_min: 5,
            skip_after_secs: 60,
            max_skips: UNLIMITED,
            skips_used: 7,
            last_skip: 123,
            snooze_until: 456,
            background: Some(PathBuf::from("/tmp/pics")),
            message: "Look away 🐾".into(),
            pause_in_calls: false,
            call_exits_break: false,
            natural_breaks: false,
            breaks_today: 3,
            last_break: 789,
            awake_until: FOREVER,
            awake_choice: -1,
        };
        let parsed = Config::parse(&c.to_text());
        assert_eq!(parsed, c);
    }

    #[test]
    fn keep_awake_state_is_validated() {
        // An expired deadline is cleared.
        let c = Config::parse(&format!("awake_until={}\n", now_secs() - 60));
        assert_eq!(c.awake_until, 0);
        assert_eq!(c.awake_choice, 0);
        // A live deadline survives, and a missing choice is derived from it.
        let deadline = now_secs() + 30 * 60;
        let c = Config::parse(&format!("awake_until={deadline}\n"));
        assert_eq!(c.awake_until, deadline);
        assert_eq!(c.awake_choice, 30);
        // A saved choice is preserved while the timer runs.
        let c = Config::parse(&format!("awake_until={deadline}\nawake_choice=300\n"));
        assert_eq!(c.awake_choice, 300);
        // Far-future deadlines are rejected unless they are the forever sentinel.
        let c = Config::parse(&format!("awake_until={}\n", now_secs() + 48 * 3600));
        assert_eq!(c.awake_until, 0);
        let c = Config::parse(&format!("awake_until={FOREVER}\nawake_choice=60\n"));
        assert_eq!(c.awake_until, FOREVER);
        assert_eq!(c.awake_choice, -1);
    }

    #[test]
    fn break_stats_rollover_and_reset() {
        let mut c = Config {
            breaks_today: 4,
            last_break: now_secs(),
            ..Default::default()
        };
        assert_eq!(c.breaks_today_count(), 4);
        c.record_break();
        assert_eq!(c.breaks_today_count(), 5);
        // A stale timestamp from a previous day resets the count.
        c.last_break = now_secs().saturating_sub(2 * 24 * 3600);
        assert_eq!(c.breaks_today_count(), 0);
        c.record_break();
        assert_eq!(c.breaks_today_count(), 1);
        // Resetting skips clears today's usage.
        c.skips_used = 2;
        c.last_skip = now_secs();
        c.reset_skips();
        assert_eq!(c.skips_used_today(), 0);
    }
}
