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
        }
    }
}

impl Config {
    pub fn load() -> Option<Self> {
        let text = fs::read_to_string(config_path()).ok()?;
        let mut c = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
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
                _ => {}
            }
        }
        Some(c)
    }

    pub fn save(&self) {
        if let Err(e) = self.write() {
            eprintln!("pawse: could not save {}: {e}", config_path().display());
        }
    }

    fn write(&self) -> io::Result<()> {
        fs::create_dir_all(support_dir())?;
        let background = self
            .background
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tmp = config_path().with_extension("tmp");
        fs::write(
            &tmp,
            format!(
                "work_minutes={}\nbreak_minutes={}\nskip_after_seconds={}\nmax_skips_per_day={}\n\
                 skips_used={}\nlast_skip={}\nsnooze_until={}\nbackground={}\nmessage={}\n\
                 pause_in_calls={}\ncall_exits_break={}\n",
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
            ),
        )?;
        fs::rename(tmp, config_path())
    }

    pub fn skips_left(&self) -> Option<u64> {
        if self.max_skips == UNLIMITED {
            return None;
        }
        let used = if is_today(self.last_skip) { self.skips_used } else { 0 };
        Some((self.max_skips.max(0) as u64).saturating_sub(used))
    }

    pub fn skips_used_today(&self) -> u64 {
        if is_today(self.last_skip) { self.skips_used } else { 0 }
    }

    pub fn register_skip(&mut self) {
        self.skips_used = self.skips_used_today() + 1;
        self.last_skip = now_secs();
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
    let Ok(exe) = std::env::current_exe() else { return };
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
    let Ok(file) = File::create(support_dir().join("instance.lock")) else { return Ok(None) };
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
