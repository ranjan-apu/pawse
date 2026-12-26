use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSButton, NSColor,
    NSControlStateValueOff, NSControlStateValueOn, NSFontWeightBold, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSModalResponseOK, NSOpenPanel,
    NSPopUpButton, NSSegmentSwitchTracking, NSSegmentedControl, NSTextAlignment, NSTextField,
    NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindow, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSString, NSUserDefaults, ns_string,
};

use crate::config::{self, FOREVER, UNLIMITED};
use crate::ui::{card, flipped, label, minutes, popup, rect, set_layer_image, symbol_view};
use crate::{Delegate, Phase, media};

pub const SNOOZE_CHOICES: [u64; 5] = [30, 60, 120, 240, 0];
/// Keep-awake durations in minutes; `-1` means "until I turn it off"
/// (unlike snooze, where 0 is the forever sentinel).
pub const AWAKE_CHOICES: [i64; 7] = [30, 60, 120, 240, 300, 480, -1];
const WORK_CHOICES: [u64; 10] = [15, 20, 25, 30, 40, 45, 50, 60, 90, 120];
const BREAK_CHOICES: [u64; 8] = [1, 2, 3, 5, 10, 15, 20, 30];
const SKIP_CHOICES: [i64; 6] = [0, 1, 2, 3, 5, UNLIMITED];
const SKIP_AFTER_CHOICES: [u64; 6] = [0, 15, 30, 60, 120, 300];

const W: f64 = 860.0;
const H: f64 = 800.0;
const M: f64 = 24.0;
const COL: f64 = 394.0;
const P: f64 = 18.0;
const CW: f64 = 180.0;

pub struct SettingsUi {
    pub window: Retained<NSWindow>,
    next_label: Retained<NSTextField>,
    work: Retained<NSPopUpButton>,
    brk: Retained<NSPopUpButton>,
    awake: Retained<NSPopUpButton>,
    background: Retained<NSPopUpButton>,
    bg_path: Retained<NSTextField>,
    message: Retained<NSTextField>,
    thumb: Retained<NSView>,
    skips: Retained<NSPopUpButton>,
    skip_after: Retained<NSPopUpButton>,
    skips_used: Retained<NSTextField>,
    dnd_status: Retained<NSTextField>,
    resume: Retained<NSButton>,
    call_pause: Retained<NSButton>,
    call_exit: Retained<NSButton>,
    login: Retained<NSButton>,
    natural: Retained<NSButton>,
    stats: Retained<NSTextField>,
}

impl Delegate {
    pub(crate) fn show_settings(&self) {
        if matches!(self.ivars().phase.get(), Some(Phase::Break { .. })) {
            return;
        }
        let mtm = self.mtm();
        if self.ivars().settings.borrow().is_none() {
            let ui = self.build_settings(mtm);
            *self.ivars().settings.borrow_mut() = Some(ui);
        }
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        self.refresh_settings();
        self.refresh_thumb();
        if let Some(ui) = self.ivars().settings.borrow().as_ref() {
            ui.window.makeKeyAndOrderFront(None);
            ui.window.makeFirstResponder(None);
        }
    }

    pub(crate) fn settings_closed(&self) {
        self.save_message();
        if let Some(ui) = self.ivars().settings.borrow().as_ref() {
            set_layer_image(&ui.thumb, None);
        }
        if !matches!(self.ivars().phase.get(), Some(Phase::Break { .. })) {
            NSApplication::sharedApplication(self.mtm())
                .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        }
    }

    pub(crate) fn save_message(&self) {
        let Some(text) = self
            .ivars()
            .settings
            .borrow()
            .as_ref()
            .map(|ui| ui.message.stringValue().to_string())
        else {
            return;
        };
        let text = text.trim();
        let mut cfg = self.ivars().config.borrow_mut();
        let new = if text.is_empty() {
            config::Config::default().message
        } else {
            text.to_string()
        };
        if cfg.message != new {
            cfg.message = new;
            cfg.save();
        }
    }

    pub(crate) fn choose_background(&self) -> bool {
        let mtm = self.mtm();
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(true);
        panel.setAllowsMultipleSelection(false);
        panel.setMessage(Some(ns_string!(
            "Choose a photo, a video, or a folder of photos and videos"
        )));
        panel.setPrompt(Some(ns_string!("Use")));
        if panel.runModal() != NSModalResponseOK {
            return false;
        }
        let Some(path) = panel.URL().and_then(|u| u.path()) else {
            return false;
        };
        let path = PathBuf::from(path.to_string());
        if media::custom(&path).is_empty() {
            return false;
        }
        let mut cfg = self.ivars().config.borrow_mut();
        cfg.background = Some(path);
        cfg.save();
        true
    }

    pub(crate) fn refresh_thumb(&self) {
        let guard = self.ivars().settings.borrow();
        let Some(ui) = guard.as_ref() else { return };
        let files = media::resolve(self.ivars().config.borrow().background.as_deref());
        let image = files.iter().find(|p| media::is_image(p)).and_then(|p| {
            NSImage::initWithContentsOfFile(
                NSImage::alloc(),
                &NSString::from_str(&p.to_string_lossy()),
            )
        });
        set_layer_image(&ui.thumb, image.as_deref());
    }

    pub(crate) fn refresh_settings(&self) {
        let guard = self.ivars().settings.borrow();
        let Some(ui) = guard.as_ref() else { return };
        let cfg = self.ivars().config.borrow();

        select_or_add(&ui.work, cfg.work_min as isize, || minutes(cfg.work_min));
        select_or_add(&ui.brk, cfg.break_min as isize, || minutes(cfg.break_min));
        select_or_add(&ui.skips, cfg.max_skips as isize, || {
            format!("{} per day", cfg.max_skips)
        });
        select_or_add(&ui.skip_after, cfg.skip_after_secs as isize, || {
            format!("{} seconds", cfg.skip_after_secs)
        });
        select_or_add(&ui.awake, cfg.awake_choice as isize, || {
            if cfg.awake_choice < 0 {
                "Until I turn it off".into()
            } else {
                minutes(cfg.awake_choice as u64)
            }
        });
        ui.background
            .selectItemWithTag(cfg.background.is_some() as isize);

        let bg_text = match &cfg.background {
            None => format!("Built-in collection · {} items", media::builtin().len()),
            Some(p) => {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if p.is_dir() {
                    format!("📁 {name} · {} items", media::custom(p).len())
                } else {
                    name
                }
            }
        };
        ui.bg_path.setStringValue(&NSString::from_str(&bg_text));
        if ui.message.currentEditor().is_none() {
            ui.message.setStringValue(&NSString::from_str(&cfg.message));
        }

        let used = match cfg.max_skips {
            0 => "Strict mode, no skips".to_string(),
            UNLIMITED => format!("{} used today", cfg.skips_used_today()),
            max => format!(
                "{} of {max} used today",
                cfg.skips_used_today().min(max as u64)
            ),
        };
        ui.skips_used.setStringValue(&NSString::from_str(&used));
        ui.login.setState(if config::launch_at_login() {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        ui.call_pause.setState(if cfg.pause_in_calls {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        ui.call_exit.setState(if cfg.call_exits_break {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        ui.natural.setState(if cfg.natural_breaks {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        let taken = cfg.breaks_today_count();
        ui.stats.setStringValue(&NSString::from_str(&format!(
            "Today: {taken} {} · {} skipped",
            if taken == 1 { "break" } else { "breaks" },
            cfg.skips_used_today()
        )));

        let (dnd, snoozed) = match cfg.snooze_until {
            0 => match self.call_status() {
                Some(s) => (s, false),
                None if cfg.pause_in_calls => {
                    ("Breaks are on · watching for calls".to_string(), false)
                }
                None => ("Breaks are on".to_string(), false),
            },
            FOREVER => ("Paused until you resume".to_string(), true),
            t => (format!("Paused until {}", format_time(t)), true),
        };
        ui.dnd_status.setStringValue(&NSString::from_str(&dnd));
        ui.resume.setHidden(!snoozed);
        ui.next_label
            .setStringValue(&NSString::from_str(&self.status_line()));
    }

    fn build_settings(&self, mtm: MainThreadMarker) -> SettingsUi {
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(0.0, 0.0, W, H),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::FullSizeContentView,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("Pawse Settings"));
        window.setTitlebarAppearsTransparent(true);
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setMovableByWindowBackground(true);
        window.setDelegate(Some(ProtocolObject::from_ref(self)));

        let bg =
            NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), rect(0.0, 0.0, W, H));
        bg.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
        bg.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        bg.setState(NSVisualEffectState::FollowsWindowActiveState);
        window.setContentView(Some(&bg));
        let root = flipped(mtm, rect(0.0, 0.0, W, H));
        bg.addSubview(&root);

        let accent = NSColor::systemOrangeColor();
        let secondary = NSColor::secondaryLabelColor();
        let bold = unsafe { NSFontWeightBold };
        let semibold = unsafe { NSFontWeightSemibold };
        let medium = unsafe { NSFontWeightMedium };
        let regular = unsafe { NSFontWeightRegular };

        root.addSubview(&symbol_view(
            mtm,
            "pawprint.fill",
            30.0,
            bold,
            &accent,
            rect(M, 40.0, 44.0, 44.0),
        ));
        let title = label(mtm, "Pawse", 26.0, bold);
        title.setFrame(rect(M + 54.0, 38.0, 200.0, 32.0));
        root.addSubview(&title);
        let subtitle = label(mtm, "Gentle breaks for tired eyes", 13.0, regular);
        subtitle.setTextColor(Some(&secondary));
        subtitle.setFrame(rect(M + 55.0, 70.0, 260.0, 18.0));
        root.addSubview(&subtitle);
        let next_label = label(mtm, "", 15.0, medium);
        next_label.setAlignment(NSTextAlignment::Right);
        next_label.setFrame(rect(W - M - 380.0, 52.0, 380.0, 22.0));
        root.addSubview(&next_label);

        let section = |content: &NSView, symbol: &str, text: &str| {
            content.addSubview(&symbol_view(
                mtm,
                symbol,
                15.0,
                semibold,
                &accent,
                rect(P, 16.0, 22.0, 22.0),
            ));
            let t = label(mtm, text, 15.0, semibold);
            t.setFrame(rect(P + 30.0, 17.0, COL - 2.0 * P - 30.0, 20.0));
            content.addSubview(&t);
        };
        let row_label = |content: &NSView, y: f64, text: &str| {
            let l = label(mtm, text, 13.0, regular);
            l.setFrame(rect(P, y + 5.0, COL - 2.0 * P - CW - 8.0, 18.0));
            content.addSubview(&l);
        };
        let control_frame = |y: f64, w: f64| rect(COL - P - w, y, w, 28.0);
        let button = |title: &str, action, content: &NSView, frame| {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(self),
                    Some(action),
                    mtm,
                )
            };
            b.setFrame(frame);
            content.addSubview(&b);
            b
        };

        let left = M;
        let right = M + COL + M;
        let top = 112.0;

        let (sched, c) = card(mtm, rect(left, top, COL, 210.0));
        section(&c, "timer", "Schedule");
        row_label(&c, 52.0, "Break every");
        let work_items: Vec<_> = WORK_CHOICES
            .iter()
            .map(|&m| (minutes(m), m as isize))
            .collect();
        let work = popup(
            mtm,
            control_frame(52.0, CW),
            &work_items,
            self,
            sel!(workChanged:),
        );
        c.addSubview(&work);
        row_label(&c, 92.0, "Break length");
        let break_items: Vec<_> = BREAK_CHOICES
            .iter()
            .map(|&m| (minutes(m), m as isize))
            .collect();
        let brk = popup(
            mtm,
            control_frame(92.0, CW),
            &break_items,
            self,
            sel!(breakChanged:),
        );
        c.addSubview(&brk);
        row_label(&c, 132.0, "Need a break right now?");
        button(
            "Start Break",
            sel!(takeBreak:),
            &c,
            control_frame(132.0, CW),
        );
        let stats = label(mtm, "", 13.0, medium);
        stats.setTextColor(Some(&secondary));
        stats.setAlignment(NSTextAlignment::Center);
        stats.setFrame(rect(P, 176.0, COL - 2.0 * P, 18.0));
        c.addSubview(&stats);
        root.addSubview(&sched);

        let dnd_top = top + 210.0 + 20.0;
        let (dnd, c) = card(mtm, rect(left, dnd_top, COL, 240.0));
        section(&c, "moon.fill", "Meetings & Focus");
        let call_pause = unsafe {
            NSButton::checkboxWithTitle_target_action(
                ns_string!("Don't start breaks during Zoom, Teams or other calls"),
                Some(self),
                Some(sel!(toggleCallPause:)),
                mtm,
            )
        };
        call_pause.setFrame(rect(P, 50.0, COL - 2.0 * P, 22.0));
        c.addSubview(&call_pause);
        let call_hint = label(
            mtm,
            "Works even if you're muted with the camera off.",
            12.0,
            regular,
        );
        call_hint.setTextColor(Some(&secondary));
        call_hint.setFrame(rect(P + 20.0, 76.0, COL - 2.0 * P - 20.0, 16.0));
        c.addSubview(&call_hint);
        let call_exit = unsafe {
            NSButton::checkboxWithTitle_target_action(
                ns_string!("Leave the break screen when a call comes in"),
                Some(self),
                Some(sel!(toggleCallExit:)),
                mtm,
            )
        };
        call_exit.setFrame(rect(P, 100.0, COL - 2.0 * P, 22.0));
        c.addSubview(&call_exit);
        let desc = label(mtm, "Or pause breaks for a while:", 13.0, regular);
        desc.setTextColor(Some(&secondary));
        desc.setFrame(rect(P, 130.0, COL - 2.0 * P, 18.0));
        c.addSubview(&desc);
        let labels: Vec<Retained<NSString>> = SNOOZE_CHOICES
            .iter()
            .map(|&m| {
                NSString::from_str(&if m == 0 {
                    "Until I resume".into()
                } else {
                    minutes(m)
                })
            })
            .collect();
        let seg = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &NSArray::from_retained_slice(&labels),
                NSSegmentSwitchTracking::Momentary,
                Some(self),
                Some(sel!(snoozeSegment:)),
                mtm,
            )
        };
        seg.setFrame(rect(P, 158.0, COL - 2.0 * P, 28.0));
        c.addSubview(&seg);
        let dnd_status = label(mtm, "", 13.0, medium);
        dnd_status.setFrame(rect(P, 203.0, COL - 2.0 * P, 18.0));
        c.addSubview(&dnd_status);
        let resume = button(
            "Resume",
            sel!(resumeBreaks:),
            &c,
            control_frame(198.0, 100.0),
        );
        root.addSubview(&dnd);

        let gen_top = dnd_top + 240.0 + 20.0;
        let gen_h = H - M - gen_top;
        let (general, c) = card(mtm, rect(left, gen_top, COL, gen_h));
        section(&c, "gearshape.fill", "General");
        let login = unsafe {
            NSButton::checkboxWithTitle_target_action(
                ns_string!("Start Pawse automatically when you log in"),
                Some(self),
                Some(sel!(toggleLogin:)),
                mtm,
            )
        };
        login.setFrame(rect(P, 46.0, COL - 2.0 * P, 22.0));
        c.addSubview(&login);
        let natural = unsafe {
            NSButton::checkboxWithTitle_target_action(
                ns_string!("Natural breaks: a long absence counts as a break"),
                Some(self),
                Some(sel!(toggleNatural:)),
                mtm,
            )
        };
        natural.setFrame(rect(P, 70.0, COL - 2.0 * P, 22.0));
        natural.setToolTip(Some(ns_string!(
            "Timer restarts after sleep, a screen lock or a long pause."
        )));
        c.addSubview(&natural);
        row_label(&c, 98.0, "Keep Mac awake");
        let awake_items: Vec<_> = std::iter::once(("Off".to_string(), 0isize))
            .chain(AWAKE_CHOICES.iter().map(|&m| {
                let t = if m < 0 {
                    "Until I turn it off".to_string()
                } else {
                    minutes(m as u64)
                };
                (t, m as isize)
            }))
            .collect();
        let awake = popup(
            mtm,
            control_frame(98.0, CW),
            &awake_items,
            self,
            sel!(awakeChanged:),
        );
        awake.setToolTip(Some(ns_string!(
            "Keeps the display and Mac from sleeping; breaks still run as scheduled."
        )));
        c.addSubview(&awake);
        let version = label(
            mtm,
            concat!("Version ", env!("CARGO_PKG_VERSION")),
            12.0,
            regular,
        );
        version.setTextColor(Some(&secondary));
        version.setFrame(rect(P, gen_h - 27.0, 150.0, 16.0));
        c.addSubview(&version);
        button(
            "Quit Pawse",
            sel!(quit:),
            &c,
            control_frame(gen_h - 34.0, 110.0),
        );
        root.addSubview(&general);

        let screen_h = 408.0;
        let (screen, c) = card(mtm, rect(right, top, COL, screen_h));
        section(&c, "photo.on.rectangle.angled", "Break Screen");
        row_label(&c, 52.0, "Background");
        let background = popup(
            mtm,
            control_frame(52.0, CW + 40.0),
            &[
                ("Golden Retrievers".into(), 0),
                ("My photo, video or folder".into(), 1),
            ],
            self,
            sel!(backgroundChanged:),
        );
        c.addSubview(&background);
        let bg_path = label(mtm, "", 12.0, regular);
        bg_path.setTextColor(Some(&secondary));
        bg_path.setFrame(rect(P, 97.0, COL - 2.0 * P - 110.0, 16.0));
        c.addSubview(&bg_path);
        button(
            "Choose…",
            sel!(chooseBackground:),
            &c,
            control_frame(92.0, 100.0),
        );
        row_label(&c, 132.0, "Message");
        let message = NSTextField::textFieldWithString(ns_string!(""), mtm);
        message.setFrame(rect(COL - P - (CW + 40.0), 133.0, CW + 40.0, 24.0));
        unsafe {
            message.setTarget(Some(self));
            message.setAction(Some(sel!(messageChanged:)));
        }
        c.addSubview(&message);
        let thumb = NSView::initWithFrame(NSView::alloc(mtm), rect(P, 174.0, COL - 2.0 * P, 176.0));
        thumb.setWantsLayer(true);
        if let Some(layer) = thumb.layer() {
            layer.setCornerRadius(10.0);
            layer.setMasksToBounds(true);
            layer.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
        }
        c.addSubview(&thumb);
        let note = label(mtm, "Muted slideshow, new item every 30 s", 12.0, regular);
        note.setTextColor(Some(&secondary));
        note.setFrame(rect(P, 368.0, COL - 2.0 * P - 110.0, 16.0));
        c.addSubview(&note);
        button(
            "Preview",
            sel!(previewBreak:),
            &c,
            control_frame(362.0, 100.0),
        );
        root.addSubview(&screen);

        let skip_top = top + screen_h + 20.0;
        let (skip, c) = card(mtm, rect(right, skip_top, COL, H - M - skip_top));
        section(&c, "exclamationmark.shield.fill", "Emergency Skip");
        row_label(&c, 52.0, "Skips per day");
        let skip_items: Vec<_> = SKIP_CHOICES
            .iter()
            .map(|&n| {
                let t = match n {
                    0 => "None (strict)".to_string(),
                    UNLIMITED => "Unlimited".to_string(),
                    n => format!("{n} per day"),
                };
                (t, n as isize)
            })
            .collect();
        let skips = popup(
            mtm,
            control_frame(52.0, CW),
            &skip_items,
            self,
            sel!(skipsChanged:),
        );
        c.addSubview(&skips);
        row_label(&c, 92.0, "Show Skip button after");
        let after_items: Vec<_> = SKIP_AFTER_CHOICES
            .iter()
            .map(|&s| {
                let t = match s {
                    0 => "Immediately".to_string(),
                    s if s < 60 => format!("{s} seconds"),
                    s => minutes(s / 60),
                };
                (t, s as isize)
            })
            .collect();
        let skip_after = popup(
            mtm,
            control_frame(92.0, CW),
            &after_items,
            self,
            sel!(skipAfterChanged:),
        );
        c.addSubview(&skip_after);
        row_label(&c, 132.0, "Today");
        let skips_used = label(mtm, "", 13.0, medium);
        skips_used.setAlignment(NSTextAlignment::Right);
        skips_used.setFrame(rect(COL - P - CW - 40.0, 137.0, CW + 40.0, 18.0));
        c.addSubview(&skips_used);
        row_label(&c, 176.0, "Spent the budget anyway?");
        button(
            "Reset Today's Skips",
            sel!(resetSkips:),
            &c,
            control_frame(176.0, CW + 40.0),
        );
        root.addSubview(&skip);

        // Remember the window position across launches; centre only on the
        // very first open.
        let frame_key = ns_string!("NSWindow Frame PawseSettings");
        let had_saved_frame = NSUserDefaults::standardUserDefaults()
            .stringForKey(frame_key)
            .is_some();
        window.setFrameAutosaveName(ns_string!("PawseSettings"));
        if !had_saved_frame {
            window.center();
        }
        SettingsUi {
            window,
            next_label,
            work,
            brk,
            awake,
            background,
            bg_path,
            message,
            thumb,
            skips,
            skip_after,
            skips_used,
            dnd_status,
            resume,
            call_pause,
            call_exit,
            login,
            natural,
            stats,
        }
    }
}

fn select_or_add(popup: &NSPopUpButton, tag: isize, title: impl FnOnce() -> String) {
    if popup.selectItemWithTag(tag) {
        return;
    }
    popup.addItemWithTitle(&NSString::from_str(&format!("{} (custom)", title())));
    if let Some(item) = popup.lastItem() {
        item.setTag(tag);
    }
    popup.selectItemWithTag(tag);
}

pub fn format_time(secs: u64) -> String {
    let f = NSDateFormatter::new();
    f.setDoesRelativeDateFormatting(true);
    f.setDateStyle(NSDateFormatterStyle::ShortStyle);
    f.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    f.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(secs as f64))
        .to_string()
}
