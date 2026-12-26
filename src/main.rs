mod awake;
mod config;
mod idle;
mod media;
mod meeting;
mod overlay;
mod settings;
mod ui;
mod watchdog;

use std::cell::{Cell, OnceCell, RefCell};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate,
    NSCellImagePosition, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags,
    NSFontWeightSemibold, NSMenu, NSMenuItem, NSModalResponseOK, NSPopUpButton, NSSegmentedControl,
    NSStatusBar, NSStatusItem, NSTextField, NSVariableStatusItemLength, NSWindowDelegate,
    NSWorkspace,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSObject,
    NSObjectProtocol, NSString, NSTimer, NSURL, ns_string,
};

use config::{Config, FOREVER, now_secs};
use overlay::Overlay;
use settings::{AWAKE_CHOICES, SNOOZE_CHOICES, SettingsUi, format_time};

fn show_settings_name() -> &'static NSString {
    ns_string!("com.pawse.app.showSettings")
}

const RELEASES_URL: &str = "https://github.com/ranjan-apu/pawse/releases/latest";
const RELEASES_API: &str = "https://api.github.com/repos/ranjan-apu/pawse/releases/latest";

/// Result of a background update check, handed to the main thread by the
/// polling timer. `"offline"` and `"latest"` are sentinels; anything else
/// is a newer version string.
static UPDATE_RESULT: Mutex<Option<String>> = Mutex::new(None);

#[derive(Clone, Copy)]
pub enum Phase {
    Working {
        due: SystemTime,
    },
    Snoozed,
    Break {
        started: SystemTime,
        ends: SystemTime,
        preview: bool,
    },
}

#[derive(Default)]
pub struct Ivars {
    config: RefCell<Config>,
    phase: Cell<Option<Phase>>,
    last_tick: Cell<Option<SystemTime>>,
    locked_at: Cell<Option<SystemTime>>,
    in_call: Cell<Option<&'static str>>,
    before_break: Cell<Option<Phase>>,
    /// Consecutive ticks that an unknown app has held the microphone.
    mic_streak: Cell<u32>,
    update_busy: Cell<bool>,
    update_timer: RefCell<Option<Retained<NSTimer>>>,
    /// IOKit power assertions: the user-facing keep-awake timer and the one
    /// held while the break screen is up.
    awake_assertion: Cell<Option<u32>>,
    break_assertion: Cell<Option<u32>>,
    status: OnceCell<Retained<NSStatusItem>>,
    status_line: OnceCell<Retained<NSMenuItem>>,
    snooze_menu: OnceCell<Retained<NSMenuItem>>,
    resume_item: OnceCell<Retained<NSMenuItem>>,
    awake_menu: OnceCell<Retained<NSMenuItem>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    overlay: RefCell<Option<Overlay>>,
    settings: RefCell<Option<SettingsUi>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PawseDelegate"]
    #[ivars = Ivars]
    pub struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _n: &NSNotification) {
            self.launch();
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            self.show_settings();
            true
        }

        #[unsafe(method(applicationSupportsSecureRestorableState))]
        fn supports_secure_restorable_state(&self) -> bool {
            true
        }
    }

    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _n: &NSNotification) {
            self.settings_closed();
        }
    }

    impl Delegate {
        #[unsafe(method(tick:))]
        fn tick(&self, _t: &NSTimer) {
            self.on_tick();
        }

        #[unsafe(method(takeBreak:))]
        fn take_break(&self, _s: &AnyObject) {
            self.start_break(false);
        }

        #[unsafe(method(previewBreak:))]
        fn preview_break(&self, _s: &AnyObject) {
            self.save_message();
            self.start_break(true);
        }

        #[unsafe(method(skipBreak:))]
        fn skip_break(&self, _s: Option<&AnyObject>) {
            match self.ivars().phase.get() {
                Some(Phase::Break { preview: true, .. }) => {}
                Some(Phase::Break { started, preview: false, .. }) => {
                    let (skip_after, skips_left) = {
                        let cfg = self.ivars().config.borrow();
                        (cfg.skip_after_secs, cfg.skips_left())
                    };
                    // Esc key presses land here too, so honour the same delay
                    // and daily budget as the on-screen Skip button.
                    let elapsed = SystemTime::now()
                        .duration_since(started)
                        .unwrap_or_default()
                        .as_secs();
                    if elapsed < skip_after || skips_left == Some(0) {
                        return;
                    }
                    let mut cfg = self.ivars().config.borrow_mut();
                    cfg.register_skip();
                    cfg.save();
                }
                // Never end anything (or restart the work timer) unless a
                // break is actually on screen.
                _ => return,
            }
            self.end_break();
        }

        #[unsafe(method(snoozeMenu:))]
        fn snooze_menu(&self, item: &NSMenuItem) {
            self.snooze(item.tag() as u64);
        }

        #[unsafe(method(awakeMenu:))]
        fn awake_menu(&self, item: &NSMenuItem) {
            self.set_awake(item.tag() as i64);
        }

        #[unsafe(method(snoozeSegment:))]
        fn snooze_segment(&self, seg: &NSSegmentedControl) {
            if let Some(&m) = SNOOZE_CHOICES.get(seg.selectedSegment() as usize) {
                self.snooze(m);
            }
        }

        #[unsafe(method(resumeBreaks:))]
        fn resume_breaks(&self, _s: &AnyObject) {
            self.resume();
        }

        #[unsafe(method(showSettings:))]
        fn show_settings_action(&self, _s: &AnyObject) {
            self.show_settings();
        }

        #[unsafe(method(workChanged:))]
        fn work_changed(&self, p: &NSPopUpButton) {
            self.update_config(|c| c.work_min = p.selectedTag() as u64);
            if matches!(self.ivars().phase.get(), Some(Phase::Working { .. })) {
                self.restart_work();
            }
        }

        #[unsafe(method(breakChanged:))]
        fn break_changed(&self, p: &NSPopUpButton) {
            self.update_config(|c| c.break_min = p.selectedTag() as u64);
        }

        #[unsafe(method(skipsChanged:))]
        fn skips_changed(&self, p: &NSPopUpButton) {
            self.update_config(|c| c.max_skips = p.selectedTag() as i64);
        }

        #[unsafe(method(skipAfterChanged:))]
        fn skip_after_changed(&self, p: &NSPopUpButton) {
            self.update_config(|c| c.skip_after_secs = p.selectedTag() as u64);
        }

        #[unsafe(method(awakeChanged:))]
        fn awake_changed(&self, p: &NSPopUpButton) {
            self.set_awake(p.selectedTag() as i64);
        }

        #[unsafe(method(backgroundChanged:))]
        fn background_changed(&self, p: &NSPopUpButton) {
            if p.selectedTag() == 0 {
                self.update_config(|c| c.background = None);
            } else if self.ivars().config.borrow().background.is_none() {
                self.choose_background();
            }
            self.refresh_settings();
            self.refresh_thumb();
        }

        #[unsafe(method(chooseBackground:))]
        fn choose_background_action(&self, _s: &AnyObject) {
            if self.choose_background() {
                self.refresh_settings();
                self.refresh_thumb();
            }
        }

        #[unsafe(method(messageChanged:))]
        fn message_changed(&self, _f: &NSTextField) {
            self.save_message();
        }

        #[unsafe(method(toggleCallPause:))]
        fn toggle_call_pause(&self, _s: &AnyObject) {
            self.update_config(|c| c.pause_in_calls = !c.pause_in_calls);
        }

        #[unsafe(method(toggleCallExit:))]
        fn toggle_call_exit(&self, _s: &AnyObject) {
            self.update_config(|c| c.call_exits_break = !c.call_exits_break);
        }

        #[unsafe(method(toggleLogin:))]
        fn toggle_login(&self, _s: &AnyObject) {
            config::set_launch_at_login(!config::launch_at_login());
            self.refresh_settings();
        }

        #[unsafe(method(toggleNatural:))]
        fn toggle_natural(&self, _s: &AnyObject) {
            self.update_config(|c| c.natural_breaks = !c.natural_breaks);
        }

        #[unsafe(method(resetSkips:))]
        fn reset_skips(&self, _s: &AnyObject) {
            self.update_config(|c| c.reset_skips());
        }

        #[unsafe(method(checkUpdates:))]
        fn check_updates(&self, _s: &AnyObject) {
            self.start_update_check();
        }

        #[unsafe(method(updatePoll:))]
        fn update_poll(&self, _t: &NSTimer) {
            self.finish_update_check();
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _s: &AnyObject) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }

        #[unsafe(method(screenLocked:))]
        fn screen_locked(&self, _n: &NSNotification) {
            self.ivars().locked_at.set(Some(SystemTime::now()));
        }

        #[unsafe(method(screenUnlocked:))]
        fn screen_unlocked(&self, _n: &NSNotification) {
            if let Some(at) = self.ivars().locked_at.take() {
                let away = SystemTime::now().duration_since(at).unwrap_or_default();
                if away >= self.break_len()
                    && matches!(self.ivars().phase.get(), Some(Phase::Working { .. }))
                {
                    self.restart_work();
                }
            }
        }

        #[unsafe(method(screensChanged:))]
        fn screens_changed(&self, _n: &NSNotification) {
            // A display was plugged in, unplugged or reconfigured. If the
            // break overlay is up, rebuild it so every current screen is
            // covered.
            self.rebuild_overlay();
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        unsafe { msg_send![super(this), init] }
    }

    pub(crate) fn break_len(&self) -> Duration {
        Duration::from_secs(self.ivars().config.borrow().break_min * 60)
    }

    pub(crate) fn update_config(&self, f: impl FnOnce(&mut Config)) {
        {
            let mut cfg = self.ivars().config.borrow_mut();
            f(&mut cfg);
            cfg.save();
        }
        self.refresh_settings();
    }

    fn launch(&self) {
        let mtm = self.mtm();
        let first_run = match Config::load() {
            Some(cfg) => {
                *self.ivars().config.borrow_mut() = cfg;
                false
            }
            None => {
                self.ivars().config.borrow().save();
                true
            }
        };
        if config::running_from_bundle() && (first_run || config::launch_at_login()) {
            config::set_launch_at_login(true);
        }
        self.sync_awake_assertion();

        NSApplication::sharedApplication(mtm).setMainMenu(Some(&main_menu(mtm, self)));
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = item.button(mtm)
            && let Some(img) = ui::symbol("pawprint.fill", 13.0, unsafe { NSFontWeightSemibold })
        {
            img.setTemplate(true);
            button.setImage(Some(&img));
            button.setImagePosition(NSCellImagePosition::ImageLeft);
        }
        item.setMenu(Some(&self.build_menu(mtm)));
        let _ = self.ivars().status.set(item);

        let center = NSDistributedNotificationCenter::defaultCenter();
        unsafe {
            center.addObserver_selector_name_object(
                self,
                sel!(screenLocked:),
                Some(ns_string!("com.apple.screenIsLocked")),
                None,
            );
            center.addObserver_selector_name_object(
                self,
                sel!(screenUnlocked:),
                Some(ns_string!("com.apple.screenIsUnlocked")),
                None,
            );
            center.addObserver_selector_name_object(
                self,
                sel!(showSettings:),
                Some(show_settings_name()),
                None,
            );
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                self,
                sel!(screensChanged:),
                Some(ns_string!(
                    "NSApplicationDidChangeScreenParametersNotification"
                )),
                None,
            );
        }

        let snooze_until = self.ivars().config.borrow().snooze_until;
        if snooze_until > now_secs() {
            self.set_phase(Phase::Snoozed);
        } else {
            if snooze_until != 0 {
                self.update_config(|c| c.snooze_until = 0);
            }
            self.restart_work();
        }
        if first_run {
            self.show_settings();
        }
    }

    fn build_menu(&self, mtm: MainThreadMarker) -> Retained<NSMenu> {
        let menu = NSMenu::new(mtm);
        let status_line = NSMenuItem::new(mtm);
        status_line.setEnabled(false);
        menu.addItem(&status_line);
        let _ = self.ivars().status_line.set(status_line);
        menu.addItem(&NSMenuItem::separatorItem(mtm));

        menu.addItem(&menu_item(
            mtm,
            self,
            "Take a Break Now",
            sel!(takeBreak:),
            "",
        ));
        let snooze = NSMenuItem::new(mtm);
        snooze.setTitle(ns_string!("Pause Breaks"));
        let sub = NSMenu::new(mtm);
        for m in SNOOZE_CHOICES {
            let title = if m == 0 {
                "Until I Resume".to_string()
            } else {
                format!("For {}", ui::minutes(m))
            };
            let item = menu_item(mtm, self, &title, sel!(snoozeMenu:), "");
            item.setTag(m as isize);
            sub.addItem(&item);
        }
        snooze.setSubmenu(Some(&sub));
        menu.addItem(&snooze);
        let _ = self.ivars().snooze_menu.set(snooze);
        let resume = menu_item(mtm, self, "Resume Breaks", sel!(resumeBreaks:), "");
        menu.addItem(&resume);
        let _ = self.ivars().resume_item.set(resume);

        let awake_item = NSMenuItem::new(mtm);
        awake_item.setTitle(ns_string!("Keep Mac Awake"));
        let awake_sub = NSMenu::new(mtm);
        let off = menu_item(mtm, self, "Off", sel!(awakeMenu:), "");
        off.setTag(0);
        awake_sub.addItem(&off);
        awake_sub.addItem(&NSMenuItem::separatorItem(mtm));
        for m in AWAKE_CHOICES {
            let title = if m < 0 {
                "Until I Turn It Off".to_string()
            } else {
                format!("For {}", ui::minutes(m as u64))
            };
            let item = menu_item(mtm, self, &title, sel!(awakeMenu:), "");
            item.setTag(m as isize);
            awake_sub.addItem(&item);
        }
        awake_item.setSubmenu(Some(&awake_sub));
        menu.addItem(&awake_item);
        let _ = self.ivars().awake_menu.set(awake_item);

        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&menu_item(
            mtm,
            self,
            "Check for Updates…",
            sel!(checkUpdates:),
            "",
        ));
        menu.addItem(&menu_item(mtm, self, "Settings…", sel!(showSettings:), ","));
        menu.addItem(&menu_item(mtm, self, "Quit Pawse", sel!(quit:), "q"));
        menu
    }

    fn snooze(&self, minutes: u64) {
        let until = if minutes == 0 {
            FOREVER
        } else {
            now_secs() + minutes * 60
        };
        self.update_config(|c| c.snooze_until = until);
        self.set_phase(Phase::Snoozed);
    }

    fn resume(&self) {
        self.update_config(|c| c.snooze_until = 0);
        self.restart_work();
    }

    pub(crate) fn restart_work(&self) {
        let due =
            SystemTime::now() + Duration::from_secs(self.ivars().config.borrow().work_min * 60);
        self.set_phase(Phase::Working { due });
    }

    pub(crate) fn set_awake(&self, minutes: i64) {
        let until = match minutes {
            0 => 0,
            m if m < 0 => FOREVER,
            m => now_secs() + m as u64 * 60,
        };
        self.update_config(|c| {
            c.awake_until = until;
            c.awake_choice = minutes;
        });
        self.sync_awake_assertion();
        self.update_status();
    }

    fn awake_active(&self) -> bool {
        let until = self.ivars().config.borrow().awake_until;
        until == FOREVER || until > now_secs()
    }

    /// Create or drop the keep-awake power assertion to match the config.
    fn sync_awake_assertion(&self) {
        let active = self.awake_active();
        match (active, self.ivars().awake_assertion.get()) {
            (true, None) => {
                let id = awake::acquire("Pawse is keeping the Mac awake");
                if id.is_none() {
                    eprintln!("pawse: could not create the keep-awake power assertion");
                }
                self.ivars().awake_assertion.set(id);
            }
            (false, Some(id)) => {
                awake::release(id);
                self.ivars().awake_assertion.set(None);
            }
            _ => {}
        }
    }

    pub(crate) fn acquire_break_assertion(&self) {
        if self.ivars().break_assertion.get().is_none() {
            self.ivars()
                .break_assertion
                .set(awake::acquire("Pawse break screen is showing"));
        }
    }

    pub(crate) fn release_break_assertion(&self) {
        if let Some(id) = self.ivars().break_assertion.take() {
            awake::release(id);
        }
    }

    fn awake_status(&self) -> Option<String> {
        let until = self.ivars().config.borrow().awake_until;
        if until == FOREVER {
            Some("Mac awake until turned off".to_string())
        } else if until > now_secs() {
            Some(format!(
                "Mac awake {} left",
                ui::duration_left(until - now_secs())
            ))
        } else {
            None
        }
    }

    pub(crate) fn set_phase(&self, phase: Phase) {
        self.ivars().phase.set(Some(phase));
        self.ivars().in_call.set(None);
        self.ivars().last_tick.set(Some(SystemTime::now()));
        let interval = match phase {
            Phase::Break { .. } => 1.0,
            _ => 10.0,
        };
        self.schedule_timer(interval);
        self.update_status();
        self.refresh_settings();
    }

    fn schedule_timer(&self, interval: f64) {
        if let Some(old) = self.ivars().timer.borrow_mut().take() {
            old.invalidate();
        }
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                interval,
                self,
                sel!(tick:),
                None,
                true,
            )
        };
        timer.setTolerance(interval * 0.2);
        *self.ivars().timer.borrow_mut() = Some(timer);
    }

    fn on_tick(&self) {
        let now = SystemTime::now();
        let gap = self
            .ivars()
            .last_tick
            .replace(Some(now))
            .and_then(|t| now.duration_since(t).ok())
            .unwrap_or_default();

        let awake_until = self.ivars().config.borrow().awake_until;
        if awake_until != 0 && awake_until != FOREVER && now_secs() >= awake_until {
            self.update_config(|c| {
                c.awake_until = 0;
                c.awake_choice = 0;
            });
            self.sync_awake_assertion();
            self.update_status();
        }

        match self.ivars().phase.get() {
            Some(Phase::Working { due }) => {
                let locked = self.ivars().locked_at.get().is_some();
                if gap >= self.break_len() {
                    self.restart_work();
                } else if now >= due && !locked {
                    let call = if self.ivars().config.borrow().pause_in_calls {
                        meeting::active_call()
                    } else {
                        None
                    };
                    match call {
                        Some(app) => {
                            // An unknown app holding the microphone gets a
                            // second tick of trust, so a brief audio blip
                            // does not defer the break.
                            let streak = self.ivars().mic_streak.get().saturating_add(1);
                            self.ivars().mic_streak.set(streak);
                            self.ivars().in_call.set(Some(app));
                            if app != "Microphone" || streak >= 2 {
                                self.update_status();
                                self.refresh_settings();
                            }
                        }
                        None => {
                            self.ivars().mic_streak.set(0);
                            let natural = self.ivars().config.borrow().natural_breaks;
                            if natural && idle::idle_secs() >= self.break_len().as_secs() as f64 {
                                // The user has been away from input that long
                                // already: the absence was the break, so
                                // restart the interval instead.
                                self.restart_work();
                            } else {
                                self.start_break(false);
                            }
                        }
                    }
                } else {
                    self.ivars().mic_streak.set(0);
                    if self.ivars().in_call.get().is_some() && meeting::active_call().is_none() {
                        self.ivars().in_call.set(None);
                    }
                    self.update_status();
                    self.refresh_settings();
                }
            }
            Some(Phase::Snoozed) => {
                if now_secs() >= self.ivars().config.borrow().snooze_until {
                    self.resume();
                }
            }
            Some(Phase::Break { ends, preview, .. }) => {
                watchdog::heartbeat();
                let call_exits_break = self.ivars().config.borrow().call_exits_break;
                if now >= ends {
                    if !preview {
                        self.update_config(|c| c.record_break());
                    }
                    self.end_break();
                } else if call_exits_break && let Some(call) = meeting::active_call() {
                    // A call arrived while the screen was covered: get out of the way
                    // so the user can accept or decline it.
                    self.end_break();
                    self.ivars().in_call.set(Some(call));
                    self.update_status();
                    self.refresh_settings();
                } else {
                    self.update_overlay(now);
                    self.update_status();
                }
            }
            None => {}
        }
    }

    pub(crate) fn call_status(&self) -> Option<String> {
        self.ivars().in_call.get().map(|app| match app {
            "Microphone" => "Microphone in use, break waits".to_string(),
            app => format!("{app} call detected, break waits"),
        })
    }

    pub(crate) fn status_line(&self) -> String {
        let now = SystemTime::now();
        let mut line = match self.ivars().phase.get() {
            Some(Phase::Working { .. }) if self.ivars().in_call.get().is_some() => {
                self.call_status().unwrap_or_default()
            }
            Some(Phase::Working { due }) => {
                let m = due
                    .duration_since(now)
                    .unwrap_or_default()
                    .as_secs()
                    .div_ceil(60);
                format!("Next break in {}", ui::minutes(m.max(1)))
            }
            Some(Phase::Snoozed) => match self.ivars().config.borrow().snooze_until {
                FOREVER => "Breaks paused".to_string(),
                t => format!("Breaks paused until {}", format_time(t)),
            },
            Some(Phase::Break { .. }) => "On a break".to_string(),
            None => String::new(),
        };
        if let Some(awake) = self.awake_status() {
            if !line.is_empty() {
                line.push_str(" · ");
            }
            line.push_str(&awake);
        }
        line
    }

    /// Kick off a manual update check: a background curl of the GitHub
    /// releases API, polled from the main thread by a short timer.
    fn start_update_check(&self) {
        if self.ivars().update_busy.get() {
            return;
        }
        self.ivars().update_busy.set(true);
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                0.5,
                self,
                sel!(updatePoll:),
                None,
                true,
            )
        };
        *self.ivars().update_timer.borrow_mut() = Some(timer);
        std::thread::spawn(|| {
            let result = latest_release();
            *UPDATE_RESULT.lock().unwrap() = Some(result);
        });
    }

    fn finish_update_check(&self) {
        let Some(result) = UPDATE_RESULT.lock().unwrap().take() else {
            return;
        };
        if let Some(t) = self.ivars().update_timer.borrow_mut().take() {
            t.invalidate();
        }
        self.ivars().update_busy.set(false);
        self.show_update_alert(&result);
    }

    fn show_update_alert(&self, result: &str) {
        let mtm = self.mtm();
        let current = env!("CARGO_PKG_VERSION");
        let alert = NSAlert::new(mtm);
        match result {
            "offline" => {
                alert.setMessageText(&NSString::from_str("Could not check for updates"));
                alert.setInformativeText(&NSString::from_str(
                    "Check your internet connection and try again.",
                ));
            }
            "latest" => {
                alert.setMessageText(&NSString::from_str("Pawse is up to date"));
                alert.setInformativeText(&NSString::from_str(&format!(
                    "Pawse {current} is the newest released version."
                )));
            }
            latest => {
                alert.setMessageText(&NSString::from_str(&format!("Pawse {latest} is available")));
                alert.setInformativeText(&NSString::from_str(&format!(
                    "You have Pawse {current}. Download the new version from GitHub."
                )));
                alert.addButtonWithTitle(&NSString::from_str("View Release"));
                alert.addButtonWithTitle(&NSString::from_str("Later"));
                if alert.runModal() == NSModalResponseOK
                    && let Some(url) = NSURL::URLWithString(&NSString::from_str(RELEASES_URL))
                {
                    let _ = NSWorkspace::sharedWorkspace().openURL(&url);
                }
                return;
            }
        }
        let _ = alert.runModal();
    }

    fn update_status(&self) {
        let Some(item) = self.ivars().status.get() else {
            return;
        };
        let now = SystemTime::now();
        let phase = self.ivars().phase.get();
        let mut text = match phase {
            Some(Phase::Working { .. }) if self.ivars().in_call.get().is_some() => {
                " in call".to_string()
            }
            Some(Phase::Working { due }) => {
                format!(
                    " {}m",
                    due.duration_since(now)
                        .unwrap_or_default()
                        .as_secs()
                        .div_ceil(60)
                )
            }
            Some(Phase::Snoozed) => " paused".to_string(),
            Some(Phase::Break { ends, .. }) => {
                format!(
                    " {}",
                    ui::mmss(ends.duration_since(now).unwrap_or_default().as_secs())
                )
            }
            None => String::new(),
        };
        if self.awake_active() && !text.is_empty() {
            // Same at-a-glance cue as the Caffeine app's coffee cup.
            text.push_str(" ☕");
        }
        if let Some(button) = item.button(self.mtm()) {
            button.setTitle(&NSString::from_str(&text));
        }
        let snoozed = matches!(phase, Some(Phase::Snoozed));
        if let Some(line) = self.ivars().status_line.get() {
            line.setTitle(&NSString::from_str(&self.status_line()));
        }
        if let Some(i) = self.ivars().resume_item.get() {
            i.setHidden(!snoozed);
        }
        if let Some(i) = self.ivars().snooze_menu.get() {
            i.setHidden(snoozed);
        }
        if let Some(entry) = self.ivars().awake_menu.get() {
            let until = self.ivars().config.borrow().awake_until;
            let title = if until == FOREVER {
                "Keep Mac Awake (On)".to_string()
            } else if until > now_secs() {
                format!(
                    "Keep Mac Awake ({} left)",
                    ui::duration_left(until - now_secs())
                )
            } else {
                "Keep Mac Awake".to_string()
            };
            entry.setTitle(&NSString::from_str(&title));
            let choice = self.ivars().config.borrow().awake_choice;
            if let Some(sub) = entry.submenu() {
                for item in sub.itemArray().iter() {
                    if item.isSeparatorItem() {
                        continue;
                    }
                    item.setState(if item.tag() as i64 == choice {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });
                }
            }
        }
    }
}

fn menu_item(
    mtm: MainThreadMarker,
    target: &AnyObject,
    title: &str,
    action: Sel,
    key: &str,
) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(action),
            &NSString::from_str(key),
        )
    };
    unsafe { item.setTarget(Some(target)) };
    item
}

fn main_menu(mtm: MainThreadMarker, target: &AnyObject) -> Retained<NSMenu> {
    let bar = NSMenu::new(mtm);
    let app_menu = NSMenu::new(mtm);
    app_menu.addItem(&menu_item(
        mtm,
        target,
        "Check for Updates…",
        sel!(checkUpdates:),
        "",
    ));
    app_menu.addItem(&menu_item(
        mtm,
        target,
        "Settings…",
        sel!(showSettings:),
        ",",
    ));
    app_menu.addItem(&NSMenuItem::separatorItem(mtm));
    app_menu.addItem(&menu_item(mtm, target, "Quit Pawse", sel!(quit:), "q"));
    let edit = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Edit"));
    for (title, action, key) in [
        ("Undo", sel!(undo:), "z"),
        ("Cut", sel!(cut:), "x"),
        ("Copy", sel!(copy:), "c"),
        ("Paste", sel!(paste:), "v"),
        ("Select All", sel!(selectAll:), "a"),
    ] {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        edit.addItem(&item);
    }
    let window = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Window"));
    let close = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            ns_string!("Close"),
            Some(sel!(performClose:)),
            ns_string!("w"),
        )
    };
    close.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
    window.addItem(&close);
    for sub in [app_menu, edit, window] {
        let item = NSMenuItem::new(mtm);
        item.setSubmenu(Some(&sub));
        bar.addItem(&item);
    }
    bar
}

/// Fetch the latest release tag from GitHub and compare it with this build.
/// Returns `"offline"`, `"latest"`, or a newer version number.
fn latest_release() -> String {
    let out = Command::new("curl")
        .args(["-sfL", "--max-time", "10", RELEASES_API])
        .output();
    let body = match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => return "offline".into(),
    };
    let tag = tag_from_json(&body);
    let latest = tag.trim_start_matches('v');
    if latest.is_empty() {
        "offline".into()
    } else if is_newer(latest, env!("CARGO_PKG_VERSION")) {
        latest.into()
    } else {
        "latest".into()
    }
}

/// Pull the release tag out of the pretty-printed GitHub API response.
fn tag_from_json(body: &str) -> String {
    body.lines()
        .find_map(|l| {
            let (k, v) = l.split_once(": ")?;
            // `  "tag_name": "v0.1.0",` — take the quoted value only.
            k.contains("tag_name")
                .then(|| v.split('"').nth(1).unwrap_or("").to_string())
        })
        .unwrap_or_default()
}

/// Dotted-numeric version comparison; missing parts count as zero.
fn is_newer(candidate: &str, current: &str) -> bool {
    let nums = |s: &str| -> Vec<u64> { s.split('.').filter_map(|p| p.parse().ok()).collect() };
    let (mut a, mut b) = (nums(candidate), nums(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

fn main() {
    let _lock = match config::instance_lock() {
        Ok(lock) => lock,
        Err(config::AlreadyRunning) => {
            unsafe {
                NSDistributedNotificationCenter::defaultCenter()
                    .postNotificationName_object_userInfo_deliverImmediately(
                        show_settings_name(),
                        None,
                        None,
                        true,
                    );
            }
            return;
        }
    };
    let mtm = MainThreadMarker::new().expect("must run on main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = Delegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_comparison() {
        let f = super::is_newer;
        assert!(f("0.2.0", "0.1.0"));
        assert!(f("1.0", "0.9.9"));
        assert!(f("0.1.1", "0.1"));
        assert!(!f("0.1.0", "0.1.0"));
        assert!(!f("0.1.0", "0.2.0"));
        assert!(!f("0.1", "0.1.0"));
        assert!(!f("garbage", "0.1.0"));
    }

    #[test]
    fn tag_is_read_from_the_github_response() {
        let body = r#"{
  "url": "https://api.github.com/repos/ranjan-apu/pawse/releases/1",
  "tag_name": "v0.2.0",
  "name": "Pawse 0.2.0"
}"#;
        assert_eq!(super::tag_from_json(body), "v0.2.0");
        assert_eq!(super::tag_from_json("{}"), "");
        assert_eq!(super::tag_from_json(""), "");
    }
}
