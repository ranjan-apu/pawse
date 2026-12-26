use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class};
use objc2_app_kit::{
    NSBox, NSBoxType, NSColor, NSFont, NSFontWeight, NSImage, NSImageSymbolConfiguration,
    NSImageView, NSLineBreakMode, NSPopUpButton, NSTextField, NSTitlePosition, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::kCAGravityResizeAspectFill;

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "PawseFlippedView"]
    pub struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

pub fn flipped(mtm: MainThreadMarker, frame: NSRect) -> Retained<NSView> {
    let view: Retained<FlippedView> =
        unsafe { objc2::msg_send![FlippedView::alloc(mtm), initWithFrame: frame] };
    Retained::into_super(view)
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

pub fn label(
    mtm: MainThreadMarker,
    text: &str,
    size: f64,
    weight: NSFontWeight,
) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    l.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    l
}

pub fn symbol(name: &str, size: f64, weight: NSFontWeight) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    let cfg = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight);
    image.imageWithSymbolConfiguration(&cfg)
}

pub fn symbol_view(
    mtm: MainThreadMarker,
    name: &str,
    size: f64,
    weight: NSFontWeight,
    tint: &NSColor,
    frame: NSRect,
) -> Retained<NSImageView> {
    let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
    if let Some(img) = symbol(name, size, weight) {
        view.setImage(Some(&img));
    }
    view.setContentTintColor(Some(tint));
    view
}

pub fn card(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSBox>, Retained<NSView>) {
    let b = NSBox::initWithFrame(NSBox::alloc(mtm), frame);
    b.setBoxType(NSBoxType::Custom);
    b.setTitlePosition(NSTitlePosition::NoTitle);
    b.setCornerRadius(14.0);
    b.setBorderWidth(1.0);
    b.setBorderColor(&NSColor::separatorColor());
    b.setFillColor(&NSColor::controlBackgroundColor().colorWithAlphaComponent(0.55));
    b.setContentViewMargins(NSSize::new(0.0, 0.0));
    let content = flipped(mtm, rect(0.0, 0.0, frame.size.width, frame.size.height));
    b.setContentView(Some(&content));
    (b, content)
}

pub fn popup(
    mtm: MainThreadMarker,
    frame: NSRect,
    items: &[(String, isize)],
    target: &AnyObject,
    action: Sel,
) -> Retained<NSPopUpButton> {
    let p = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), frame, false);
    for (title, tag) in items {
        p.addItemWithTitle(&NSString::from_str(title));
        if let Some(item) = p.lastItem() {
            item.setTag(*tag);
        }
    }
    unsafe {
        p.setTarget(Some(target));
        p.setAction(Some(action));
    }
    p
}

pub fn set_layer_image(view: &NSView, image: Option<&NSImage>) {
    let Some(layer) = view.layer() else { return };
    unsafe { layer.setContents(image.map(|i| i as &AnyObject)) };
    layer.setContentsGravity(unsafe { kCAGravityResizeAspectFill });
}

pub fn minutes(m: u64) -> String {
    match m {
        m if m % 60 == 0 && m >= 60 => {
            let h = m / 60;
            format!("{h} hour{}", if h == 1 { "" } else { "s" })
        }
        m => format!("{m} min"),
    }
}

pub fn mmss(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Remaining-time text for the keep-awake indicator, e.g. `4h 58m` or `59m`.
pub fn duration_left(secs: u64) -> String {
    let mins = secs.div_ceil(60).max(1);
    if mins >= 60 {
        format!("{}h {:02}m", mins / 60, mins % 60)
    } else {
        format!("{mins}m")
    }
}
