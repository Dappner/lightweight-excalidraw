//! Native menu bar. Items queue [`Command`]s that the app runs on its next frame. AppKit
//! matches the ⌘ shortcuts shown in the menus before key events reach egui, so on macOS the
//! shortcuts live here and nowhere else.

use std::sync::{Mutex, OnceLock};

use eframe::egui;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{NSBundle, NSObject, NSString};

use crate::app::{APP_NAME, Command};

static PENDING: Mutex<Vec<Command>> = Mutex::new(Vec::new());
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
/// The command behind each app menu item, indexed by the item's tag.
static COMMANDS: Mutex<Vec<Command>> = Mutex::new(Vec::new());

define_class!(
    // SAFETY: NSObject has no subclassing requirements and MenuTarget does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LightweightExcalidrawMenuTarget"]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(perform:))]
        fn perform(&self, item: &NSMenuItem) {
            let command = COMMANDS.lock().unwrap_or_else(|p| p.into_inner()).get(item.tag() as usize).copied();
            if let Some(command) = command {
                PENDING.lock().unwrap_or_else(|p| p.into_inner()).push(command);
                if let Some(ctx) = CONTEXT.get() {
                    ctx.request_repaint();
                }
            }
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

enum Entry {
    /// Runs an app [`Command`].
    Item(&'static str, Command, &'static str, NSEventModifierFlags),
    /// Sends a standard AppKit action up the responder chain.
    System(String, Sel, &'static str, NSEventModifierFlags),
    Updates,
    Separator,
}

pub fn take() -> Vec<Command> {
    std::mem::take(&mut PENDING.lock().unwrap_or_else(|p| p.into_inner()))
}

/// Replaces winit's default menu bar. Call on the main thread once the app has launched.
pub fn install(ctx: &egui::Context) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let _ = CONTEXT.set(ctx.clone());

    let cmd = NSEventModifierFlags::Command;
    let cmd_shift = cmd | NSEventModifierFlags::Shift;
    let cmd_option = cmd | NSEventModifierFlags::Option;
    let none = NSEventModifierFlags::empty();
    use Entry::*;
    let menus = [
        (
            APP_NAME,
            vec![
                System(format!("About {APP_NAME}"), sel!(orderFrontStandardAboutPanel:), "", none),
                Separator,
                Item("Settings…", Command::Settings, ",", cmd),
                Updates,
                Separator,
                System(format!("Hide {APP_NAME}"), sel!(hide:), "h", cmd),
                System("Hide Others".into(), sel!(hideOtherApplications:), "h", cmd_option),
                System("Show All".into(), sel!(unhideAllApplications:), "", none),
                Separator,
                Item("Quit", Command::Quit, "q", cmd),
            ],
        ),
        (
            "File",
            vec![
                Item("New Drawing…", Command::NewDrawing, "n", cmd),
                Item("Open…", Command::Open, "o", cmd),
                // ⌘K is Excalidraw's link shortcut when one element is selected, so this item goes to the link
                // editor then; AppKit gives the menu the key before egui sees it.
                Item("Open Recent…", Command::LinkOrQuickOpen, "k", cmd),
                Separator,
                Item("Save", Command::Save, "s", cmd),
                Item("Save As…", Command::SaveAs, "s", cmd_shift),
                Separator,
                Item("Reload", Command::Reload, "r", cmd),
                Item("Export…", Command::Export, "e", cmd_shift),
                Separator,
                Item("Close Tab", Command::CloseTab, "w", cmd),
                Item("Close Window", Command::CloseWindow, "w", cmd_shift),
            ],
        ),
        (
            "View",
            vec![
                Item("Zoom In", Command::ZoomIn, "=", cmd),
                Item("Zoom Out", Command::ZoomOut, "-", cmd),
                Item("Zoom to Fit", Command::Fit, "0", cmd),
            ],
        ),
        (
            "Window",
            vec![
                System("Minimize".into(), sel!(performMiniaturize:), "m", cmd),
                System("Zoom".into(), sel!(performZoom:), "", none),
                Separator,
                Item("Show Next Tab", Command::NextTab, "}", cmd),
                Item("Show Previous Tab", Command::PreviousTab, "{", cmd),
                Separator,
                Item("Show Tab 1", Command::ShowTab(0), "1", cmd),
                Item("Show Tab 2", Command::ShowTab(1), "2", cmd),
                Item("Show Tab 3", Command::ShowTab(2), "3", cmd),
                Item("Show Tab 4", Command::ShowTab(3), "4", cmd),
                Item("Show Tab 5", Command::ShowTab(4), "5", cmd),
                Item("Show Tab 6", Command::ShowTab(5), "6", cmd),
                Item("Show Tab 7", Command::ShowTab(6), "7", cmd),
                Item("Show Tab 8", Command::ShowTab(7), "8", cmd),
                Item("Show Last Tab", Command::ShowTab(usize::MAX), "9", cmd),
            ],
        ),
    ];

    let target = MenuTarget::new(mtm);
    let app = NSApplication::sharedApplication(mtm);
    let bar = NSMenu::new(mtm);
    let mut commands = COMMANDS.lock().unwrap_or_else(|p| p.into_inner());
    for (title, entries) in menus {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for entry in entries {
            let item = match entry {
                Updates => {
                    let Some(controller) = sparkle_controller(mtm) else { continue };
                    let item = menu_item(mtm, "Check for Updates…", sel!(checkForUpdates:), "", none);
                    // AppKit stores a weak target. Keep the updater alive for the application lifetime.
                    unsafe { item.setTarget(Some(&controller)) };
                    std::mem::forget(controller);
                    item
                }
                Separator => NSMenuItem::separatorItem(mtm),
                Item(title, command, key, modifiers) => {
                    let item = menu_item(mtm, title, sel!(perform:), key, modifiers);
                    // SAFETY: `target` is kept alive for the rest of the process below.
                    unsafe { item.setTarget(Some(&target)) };
                    item.setTag(commands.len() as isize);
                    commands.push(command);
                    item
                }
                // No target: AppKit sends these to the first responder / NSApplication.
                System(title, action, key, modifiers) => menu_item(mtm, &title, action, key, modifiers),
            };
            menu.addItem(&item);
        }
        let root = NSMenuItem::new(mtm);
        root.setSubmenu(Some(&menu));
        bar.addItem(&root);
        if title == "Window" {
            app.setWindowsMenu(Some(&menu));
        }
    }
    app.setMainMenu(Some(&bar));
    // Menu items hold their target weakly.
    std::mem::forget(target);
}

fn menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: Sel,
    key: &str,
    modifiers: NSEventModifierFlags,
) -> Retained<NSMenuItem> {
    // SAFETY: `action` is a valid selector taking the sender as its only argument.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(action),
            &NSString::from_str(key),
        )
    };
    item.setKeyEquivalentModifierMask(modifiers);
    item
}

/// Only distribution bundles include Sparkle. Source builds have no feed and make no update requests.
fn sparkle_controller(_mtm: MainThreadMarker) -> Option<Retained<AnyObject>> {
    let app = NSBundle::mainBundle();
    app.objectForInfoDictionaryKey(&NSString::from_str("SUFeedURL"))?;
    let path = format!("{}/Sparkle.framework", app.privateFrameworksPath()?);
    let framework = NSBundle::bundleWithPath(&NSString::from_str(&path))?;
    // SAFETY: Load only the embedded framework from the app's own signed bundle on the main thread.
    // Sparkle 2's designated initializer accepts a BOOL and two nullable delegate objects.
    unsafe {
        if !framework.load() {
            eprintln!("Could not load the bundled Sparkle updater");
            return None;
        }
        let class = AnyClass::get(c"SPUStandardUpdaterController")?;
        let controller: objc2::rc::Allocated<AnyObject> = msg_send![class, alloc];
        Some(msg_send![controller, initWithStartingUpdater: true,
            updaterDelegate: None::<&AnyObject>, userDriverDelegate: None::<&AnyObject>])
    }
}
