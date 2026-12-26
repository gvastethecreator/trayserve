//! The tray icon on macOS: a status item in the menu bar. A click opens the server; a right click
//! or a Control-click shows the menu. No Dock icon.

use crate::app::{self, Action, Item};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBitmapFormat, NSBitmapImageRep,
    NSControlStateValueOn, NSDeviceRGBColorSpace, NSEventMask, NSEventModifierFlags, NSEventType,
    NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSSize, NSString, ns_string};
use std::cell::{OnceCell, RefCell};
use trayserve::config::Config;
use trayserve::status::Dot;

pub const AT_LOGIN: &str = "Open at login";

/// 18 points, drawn at twice that for Retina screens.
const POINTS: f64 = 18.0;
const PX: usize = 36;

thread_local! {
    static ITEM: OnceCell<Retained<NSStatusItem>> = const { OnceCell::new() };
    static TARGET: OnceCell<Retained<Target>> = const { OnceCell::new() };
    /// The config that the last menu shows.
    static SHOWN: RefCell<Option<Config>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Target` does not implement `Drop`.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "TrayserveTarget"]
    struct Target;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        // SAFETY: the signature of an action method.
        #[unsafe(method(clicked:))]
        fn clicked(&self, _sender: Option<&AnyObject>) {
            let mtm = self.mtm();
            let event = NSApplication::sharedApplication(mtm).currentEvent();
            let menu = event.is_some_and(|e| {
                e.r#type() == NSEventType::RightMouseUp
                    || e.modifierFlags().contains(NSEventModifierFlags::Control)
            });
            if menu {
                popup(mtm);
            } else {
                app::act(Action::Open(0), None, "click on the icon");
            }
        }

        // SAFETY: the signature of an action method.
        #[unsafe(method(chose:))]
        fn chose(&self, sender: &NSMenuItem) {
            if let Some(a) = Action::from_id(sender.tag() as usize) {
                let cfg = SHOWN.with_borrow(|c| c.clone());
                app::act(a, cfg.as_ref(), "from the menu");
            }
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        // SAFETY: NSObject's `init` has this signature.
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

/// Runs `f` on the main thread: now if this is it, else at the next turn of its loop.
fn on_main(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    match MainThreadMarker::new() {
        Some(mtm) => f(mtm),
        None => DispatchQueue::main()
            .exec_async(move || f(MainThreadMarker::new().expect("the main queue runs on it"))),
    }
}

/// Adds `items` to `menu`, submenus included.
fn fill(mtm: MainThreadMarker, menu: &NSMenu, items: Vec<Item>, target: &AnyObject) {
    menu.setAutoenablesItems(false);
    for it in items {
        let (label, action, enabled, checked) = match it {
            Item::Line => {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
            }
            Item::Sub { label, items } => {
                let sub = NSMenu::new(mtm);
                fill(mtm, &sub, items, target);
                // SAFETY: an item without an action, holding its submenu.
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(&label),
                        None,
                        ns_string!(""),
                    )
                };
                item.setSubmenu(Some(&sub));
                menu.addItem(&item);
                continue;
            }
            Item::Entry {
                label,
                action,
                enabled,
                checked,
            } => (label, action, enabled, checked),
        };
        // SAFETY: `chose:` is a method of `Target`, which is the item's target.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(&label),
                action.as_ref().map(|_| sel!(chose:)),
                ns_string!(""),
            )
        };
        if let Some(a) = &action {
            // SAFETY: the target lives as long as the program.
            unsafe { item.setTarget(Some(target)) };
            item.setTag(a.id() as isize);
        }
        item.setEnabled(enabled && action.is_some());
        if checked == Some(true) {
            item.setState(NSControlStateValueOn);
        }
        menu.addItem(&item);
    }
}

/// Builds the menu from scratch and shows it under the icon.
fn popup(mtm: MainThreadMarker) {
    let Some((items, cfg)) = app::menu() else {
        return;
    };
    SHOWN.set(Some(cfg));
    let menu = NSMenu::new(mtm);
    TARGET.with(|t| {
        if let Some(target) = t.get() {
            fill(mtm, &menu, items, target);
        }
    });
    ITEM.with(|i| {
        let Some(item) = i.get() else { return };
        // The usual way to pop up a status item's menu: attach it, click, detach it, so that the
        // next left click opens the server again.
        item.setMenu(Some(&menu));
        if let Some(b) = item.button(mtm) {
            // SAFETY: a plain click on our own button.
            unsafe { b.performClick(None) };
        }
        item.setMenu(None);
    });
}

/// BGRA pixels as an 18-point image.
fn image(px: &[u8], size: usize) -> Option<Retained<NSImage>> {
    // SAFETY: null planes make the rep allocate its own buffer, of `size * size * 4` bytes as
    // announced, which is then filled in.
    unsafe {
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            size as isize,
            size as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            NSBitmapFormat::AlphaNonpremultiplied,
            (size * 4) as isize,
            32,
        )?;
        let dst = std::slice::from_raw_parts_mut(rep.bitmapData(), size * size * 4);
        for (d, s) in dst
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(px.as_chunks::<4>().0)
        {
            *d = [s[2], s[1], s[0], s[3]];
        }
        let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(POINTS, POINTS));
        img.addRepresentation(&rep);
        Some(img)
    }
}

/// `px`: a new picture, or none when only the tooltip changed.
fn set(mtm: MainThreadMarker, px: Option<&[u8]>, tip: &str) {
    ITEM.with(|i| {
        if let Some(b) = i.get().and_then(|item| item.button(mtm)) {
            if let Some(px) = px {
                b.setImage(image(px, PX).as_deref());
            }
            b.setToolTip(Some(&NSString::from_str(tip)));
        }
    });
}

pub fn show(cfg: &Config, dot: Dot, tip: &str) {
    let px = super::redraw(dot).then(|| app::picture(cfg, PX, dot));
    let tip = tip.to_string();
    on_main(move |mtm| set(mtm, px.as_deref(), &tip));
}

fn applescript(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A notification, through `osascript`: a program outside an app bundle cannot post its own.
pub fn say(title: &str, text: &str) {
    let script = format!(
        "display notification {} with title {}",
        applescript(text),
        applescript(title)
    );
    super::detached("/usr/bin/osascript", &["-e", &script]);
}

pub fn quit() {
    on_main(|mtm| NSApplication::sharedApplication(mtm).terminate(None));
}

pub fn open_url(url: &str) {
    super::detached("/usr/bin/open", &[url]);
}

/// Shows the icon in its first state, calls `started` and runs the app until Quit.
pub fn run(cfg: &Config, started: impl FnOnce()) {
    let mtm = MainThreadMarker::new().expect("trayserve starts on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let target = Target::new(mtm);
    if let Some(b) = item.button(mtm) {
        let t: &AnyObject = &target;
        // SAFETY: `clicked:` is a method of `Target`, which lives as long as the program.
        unsafe {
            b.setTarget(Some(t));
            b.setAction(Some(sel!(clicked:)));
        }
        b.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    }
    ITEM.with(|i| {
        let _ = i.set(item);
    });
    TARGET.with(|t| {
        let _ = t.set(target);
    });
    let (dot, tip) = app::first_look(cfg);
    show(cfg, dot, &tip);
    started();
    app.run();
}
