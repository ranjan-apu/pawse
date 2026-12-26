use std::path::PathBuf;
use std::time::SystemTime;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationPresentationOptions,
    NSAutoresizingMaskOptions, NSBackingStoreType, NSButton, NSColor, NSFont, NSFontWeightBold,
    NSFontWeightLight, NSFontWeightRegular, NSImage, NSScreen, NSScreenSaverWindowLevel,
    NSTextAlignment, NSTextField, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_av_foundation::{
    AVLayerVideoGravityResizeAspectFill, AVPlayerItem, AVPlayerLayer, AVPlayerLooper, AVQueuePlayer,
};
use objc2_foundation::{NSPoint, NSRect, NSString, NSURL, ns_string};

use crate::ui::{label, rect, set_layer_image};
use crate::{Delegate, Phase, media, watchdog};

const SLIDE_EVERY: u64 = 30;

struct Screen {
    window: Retained<NSWindow>,
    media: Retained<NSView>,
    countdown: Retained<NSTextField>,
    skip: Retained<NSButton>,
    card_w: f64,
}

pub struct Overlay {
    screens: Vec<Screen>,
    player: Option<(Retained<AVQueuePlayer>, Retained<AVPlayerLooper>)>,
    files: Vec<PathBuf>,
    next: usize,
    slide: u64,
}

define_class!(
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "PawseOverlayWindow"]
    struct OverlayWindow;

    impl OverlayWindow {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            true
        }

        // Esc: end a preview, or skip a real break subject to the same
        // delay and daily budget as the on-screen Skip button.
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            let app = NSApplication::sharedApplication(self.mtm());
            let delegate: Option<Retained<AnyObject>> = unsafe { msg_send![&app, delegate] };
            if let Some(delegate) = delegate {
                let _: () = unsafe { msg_send![&*delegate, skipBreak: self] };
            }
        }
    }
);

impl Delegate {
    pub(crate) fn start_break(&self, preview: bool) {
        if matches!(self.ivars().phase.get(), Some(Phase::Break { .. })) {
            return;
        }
        let mtm = self.mtm();
        let settings = self
            .ivars()
            .settings
            .borrow()
            .as_ref()
            .map(|ui| ui.window.clone());
        if let Some(window) = settings.filter(|w| w.isVisible()) {
            window.close();
        }
        let now = SystemTime::now();
        let ends = now + self.break_len();
        let (message, mut files) = {
            let cfg = self.ivars().config.borrow();
            (
                cfg.message.clone(),
                media::resolve(cfg.background.as_deref()),
            )
        };
        media::shuffle(&mut files);

        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);

        let screens = NSScreen::screens(mtm)
            .iter()
            .map(|s| self.build_screen(mtm, s.frame(), &message))
            .collect();
        let mut overlay = Overlay {
            screens,
            player: None,
            files,
            next: 0,
            slide: 0,
        };
        show_next_media(mtm, &mut overlay);
        for s in &overlay.screens {
            s.window.makeKeyAndOrderFront(None);
        }
        *self.ivars().overlay.borrow_mut() = Some(overlay);

        // Force Quit and logout stay available so a hung overlay can always be escaped.
        app.setPresentationOptions(
            NSApplicationPresentationOptions::HideDock
                | NSApplicationPresentationOptions::HideMenuBar
                | NSApplicationPresentationOptions::DisableProcessSwitching
                | NSApplicationPresentationOptions::DisableHideApplication
                | NSApplicationPresentationOptions::DisableAppleMenu,
        );

        // Keep the screen (and Mac) awake for the whole break so the
        // slideshow is never cut short by idle display sleep.
        self.acquire_break_assertion();
        watchdog::arm(self.break_len());
        self.ivars().before_break.set(self.ivars().phase.get());
        self.set_phase(Phase::Break {
            started: now,
            ends,
            preview,
        });
        self.update_overlay(now);
    }

    pub(crate) fn end_break(&self) {
        let phase = self.ivars().phase.get();
        self.release_break_assertion();
        watchdog::disarm();
        let app = NSApplication::sharedApplication(self.mtm());
        app.setPresentationOptions(NSApplicationPresentationOptions::Default);
        if let Some(overlay) = self.ivars().overlay.borrow_mut().take() {
            if let Some((player, _)) = &overlay.player {
                unsafe { player.pause() };
            }
            for s in &overlay.screens {
                s.window.orderOut(None);
            }
        }
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        match (phase, self.ivars().before_break.take()) {
            (Some(Phase::Break { preview: true, .. }), Some(previous)) => self.set_phase(previous),
            // A break taken manually while breaks were paused must not
            // silently un-pause them: go back to the pause.
            (_, Some(Phase::Snoozed)) => self.set_phase(Phase::Snoozed),
            _ => {
                if self.ivars().config.borrow().snooze_until != 0 {
                    self.update_config(|c| c.snooze_until = 0);
                }
                self.restart_work();
            }
        }
    }

    /// Rebuild the break overlay for the current set of screens. Used when a
    /// display is plugged in, unplugged or reconfigured mid-break, so every
    /// live screen stays covered.
    pub(crate) fn rebuild_overlay(&self) {
        if !matches!(self.ivars().phase.get(), Some(Phase::Break { .. })) {
            return;
        }
        let mtm = self.mtm();
        let message = self.ivars().config.borrow().message.clone();
        let mut guard = self.ivars().overlay.borrow_mut();
        let Some(overlay) = guard.as_mut() else {
            return;
        };
        if let Some((player, _)) = overlay.player.take() {
            unsafe { player.pause() };
        }
        for s in &overlay.screens {
            s.window.orderOut(None);
        }
        overlay.screens = NSScreen::screens(mtm)
            .iter()
            .map(|s| self.build_screen(mtm, s.frame(), &message))
            .collect();
        show_next_media(mtm, overlay);
        for s in &overlay.screens {
            s.window.makeKeyAndOrderFront(None);
        }
        drop(guard);
        self.update_overlay(SystemTime::now());
    }

    fn build_screen(&self, mtm: MainThreadMarker, frame: NSRect, message: &str) -> Screen {
        let this = OverlayWindow::alloc(mtm).set_ivars(());
        let window: Retained<OverlayWindow> = unsafe {
            msg_send![
                super(this),
                initWithContentRect: frame,
                styleMask: NSWindowStyleMask::Borderless,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        let window = Retained::into_super(window);
        unsafe { window.setReleasedWhenClosed(false) };
        window.setLevel(NSScreenSaverWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.setBackgroundColor(Some(&NSColor::blackColor()));
        window.setFrame_display(frame, false);

        let size = frame.size;
        let root = window.contentView().unwrap();

        let media =
            NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, size.width, size.height));
        media.setWantsLayer(true);
        media.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        root.addSubview(&media);

        let card_w = 620.0_f64.min(size.width - 40.0);
        let card_h = 250.0;
        let card = NSVisualEffectView::initWithFrame(
            NSVisualEffectView::alloc(mtm),
            rect((size.width - card_w) / 2.0, 70.0, card_w, card_h),
        );
        card.setMaterial(NSVisualEffectMaterial::HUDWindow);
        card.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
        card.setState(NSVisualEffectState::Active);
        card.setWantsLayer(true);
        if let Some(layer) = card.layer() {
            layer.setCornerRadius(24.0);
            layer.setMasksToBounds(true);
        }
        root.addSubview(&card);

        let white = NSColor::whiteColor();
        let title = label(mtm, message, 40.0, unsafe { NSFontWeightBold });
        title.setTextColor(Some(&white));
        title.setAlignment(NSTextAlignment::Center);
        title.setFrame(rect(16.0, card_h - 76.0, card_w - 32.0, 52.0));
        card.addSubview(&title);

        let hint = label(
            mtm,
            "Look far away, blink, stretch, drink some water.",
            18.0,
            unsafe { NSFontWeightRegular },
        );
        hint.setTextColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.75)));
        hint.setAlignment(NSTextAlignment::Center);
        hint.setFrame(rect(0.0, card_h - 110.0, card_w, 26.0));
        card.addSubview(&hint);

        let countdown = NSTextField::labelWithString(ns_string!(""), mtm);
        countdown.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
            64.0,
            unsafe { NSFontWeightLight },
        )));
        countdown.setTextColor(Some(&white));
        countdown.setAlignment(NSTextAlignment::Center);
        countdown.setFrame(rect(0.0, 60.0, card_w, 76.0));
        card.addSubview(&countdown);

        let skip = unsafe {
            NSButton::buttonWithTitle_target_action(
                ns_string!("Skip"),
                Some(self),
                Some(sel!(skipBreak:)),
                mtm,
            )
        };
        skip.setHidden(true);
        card.addSubview(&skip);

        Screen {
            window,
            media,
            countdown,
            skip,
            card_w,
        }
    }

    pub(crate) fn update_overlay(&self, now: SystemTime) {
        let Some(Phase::Break {
            started,
            ends,
            preview,
        }) = self.ivars().phase.get()
        else {
            return;
        };
        let (skip_after, skips_left) = {
            let cfg = self.ivars().config.borrow();
            (cfg.skip_after_secs, cfg.skips_left())
        };
        let elapsed = now.duration_since(started).unwrap_or_default().as_secs();
        let left = ends.duration_since(now).unwrap_or_default().as_secs();
        let (show_skip, skip_title) = if preview {
            (true, "Close Preview".to_string())
        } else {
            match skips_left {
                None => (elapsed >= skip_after, "Skip (emergency)".to_string()),
                Some(0) => (false, String::new()),
                Some(n) => (
                    elapsed >= skip_after,
                    format!("Skip (emergency) · {n} left today"),
                ),
            }
        };

        let mut guard = self.ivars().overlay.borrow_mut();
        let Some(overlay) = guard.as_mut() else {
            return;
        };
        let text = NSString::from_str(&crate::ui::mmss(left));
        let skip_title = NSString::from_str(&skip_title);
        for s in &overlay.screens {
            s.countdown.setStringValue(&text);
            if show_skip && s.skip.isHidden() {
                s.skip.setTitle(&skip_title);
                s.skip.sizeToFit();
                let bw = s.skip.frame().size.width;
                s.skip
                    .setFrameOrigin(NSPoint::new((s.card_w - bw) / 2.0, 18.0));
            }
            s.skip.setHidden(!show_skip);
        }
        let slide = elapsed / SLIDE_EVERY;
        if slide != overlay.slide && overlay.files.len() > 1 {
            overlay.slide = slide;
            show_next_media(self.mtm(), overlay);
        }
    }
}

fn show_next_media(mtm: MainThreadMarker, overlay: &mut Overlay) {
    if let Some((player, _)) = overlay.player.take() {
        unsafe { player.pause() };
    }
    for s in &overlay.screens {
        if let Some(layer) = s.media.layer() {
            unsafe {
                layer.setSublayers(None);
                layer.setContents(None);
            }
        }
    }
    if overlay.files.is_empty() {
        return;
    }
    let path = overlay.files[overlay.next % overlay.files.len()].clone();
    let ns_path = NSString::from_str(&path.to_string_lossy());

    if media::is_video(&path) {
        overlay.next += 1;
        unsafe {
            // One shared, muted, looping player drives every screen so the
            // video stays in sync across displays.
            let item = AVPlayerItem::playerItemWithURL(&NSURL::fileURLWithPath(&ns_path), mtm);
            let player = AVQueuePlayer::new(mtm);
            player.setMuted(true);
            let looper = AVPlayerLooper::playerLooperWithPlayer_templateItem(&player, &item);
            for s in &overlay.screens {
                let Some(layer) = s.media.layer() else {
                    continue;
                };
                let pl = AVPlayerLayer::playerLayerWithPlayer(Some(&player));
                if let Some(g) = AVLayerVideoGravityResizeAspectFill {
                    pl.setVideoGravity(g);
                }
                pl.setFrame(layer.bounds());
                layer.addSublayer(&pl);
            }
            player.play();
            overlay.player = Some((player, looper));
        }
    } else {
        // Photos: each screen gets its own image from the shuffled deck.
        let count = overlay.screens.len();
        for (i, s) in overlay.screens.iter().enumerate() {
            let path = &overlay.files[(overlay.next + i) % overlay.files.len()];
            let ns_path = NSString::from_str(&path.to_string_lossy());
            if let Some(image) = NSImage::initWithContentsOfFile(NSImage::alloc(), &ns_path) {
                set_layer_image(&s.media, Some(&image));
            }
        }
        overlay.next += count;
    }
}
