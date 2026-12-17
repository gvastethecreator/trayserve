//! The tray icon on macOS: a status item in the menu bar. A click opens the server; a right click
//! or a Control-click shows the menu. No Dock icon.

use crate::app::{self, Action, Item};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSApplicationActivationPolicy,
    NSBitmapFormat, NSBitmapImageRep, NSControlStateValueOn, NSDeviceRGBColorSpace, NSEventMask,
    NSEventModifierFlags, NSEventType, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSSize, NSString, ns_string};
use std::cell::OnceCell;
use std::path::Path;
use trayserve::config::Config;
use trayserve::status::{self, Phase};

pub const AT_LOGIN: &str = "Open at login";
/// macOS asks with an alert before closing another process.
pub const CONFIRMS_IN_MENU: bool = false;

/// 18 points, drawn at twice that for Retina screens.
const POINTS: f64 = 18.0;
const PX: usize = 36;

thread_local! {
    static ITEM: OnceCell<Retained<NSStatusItem>> = const { OnceCell::new() };
    static TARGET: OnceCell<Retained<Target>> = const { OnceCell::new() };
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
                app::act(Action::Open);
            }
        }

        // SAFETY: the signature of an action method.
        #[unsafe(method(chose:))]
        fn chose(&self, sender: &NSMenuItem) {
            if let Some(a) = Action::from_id(sender.tag() as usize) {
                app::act(a);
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

/// Builds the menu from scratch and shows it under the icon.
fn popup(mtm: MainThreadMarker) {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    TARGET.with(|t| {
        let Some(target) = t.get() else { return };
        let target: &AnyObject = target;
        for it in app::menu() {
            let Item::Entry {
                label,
                action,
                enabled,
                checked,
            } = it
            else {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                continue;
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

fn set(mtm: MainThreadMarker, px: &[u8], tip: &str) {
    ITEM.with(|i| {
        if let Some(b) = i.get().and_then(|item| item.button(mtm)) {
            b.setImage(image(px, PX).as_deref());
            b.setToolTip(Some(&NSString::from_str(tip)));
        }
    });
}

pub fn show(cfg: &Config, phase: &Phase) {
    let px = app::picture(cfg, PX, status::dot(phase));
    let tip = status::tooltip(&cfg.name, phase);
    on_main(move |mtm| set(mtm, &px, &tip));
}

/// Every `show` draws the icon again: nothing to forget.
pub fn reset() {}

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

/// Asks a yes or no question. Cancel is the default button.
pub fn confirm(_title: &str, text: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let (head, rest) = text.split_once("\n\n").unwrap_or((text, ""));
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(head));
    alert.setInformativeText(&NSString::from_str(rest));
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.addButtonWithTitle(ns_string!("Cancel"));
    alert.addButtonWithTitle(ns_string!("Close"));
    // An app without a Dock icon has to come forward, or the alert opens behind other windows.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    alert.runModal() == NSAlertFirstButtonReturn + 1
}

pub fn quit() {
    on_main(|mtm| NSApplication::sharedApplication(mtm).terminate(None));
}

pub fn open_url(url: &str) {
    super::detached("/usr/bin/open", &[url]);
}

pub fn fail(msg: &str) -> ! {
    eprintln!("trayserve: {msg}");
    say("trayserve", msg);
    std::process::exit(1)
}

pub fn print(text: &str) {
    println!("{text}");
}

pub fn load_base(path: &Path, size: usize) -> Option<Vec<u8>> {
    trayserve::image::load(path, size)
}

pub fn own_icon(size: usize) -> Vec<u8> {
    trayserve::icon::draw_base(size)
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
    show(cfg, &Phase::Unknown);
    started();
    app.run();
}
