//! Automatic updates through Sparkle, in distribution builds only: source builds have no feed and
//! make no update requests.
//!
//! Sparkle checks daily and downloads a new version in the background without any window of its
//! own (`SUAutomaticallyUpdate` in the bundle). Once the download is verified it hands over a block
//! that installs and relaunches; the app then shows an update button at the top right, and the
//! version installs on that click (after every tab is saved) or when the app quits. Settings shows
//! the version and checks on request.

/// Where the updater is, for Settings and the update button. Only Sparkle, on macOS, moves it past
/// `Idle`.
#[derive(Clone, PartialEq, Debug, Default)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Downloading(String),
    /// Downloaded and verified: installs on the next quit, or now with [`install_now`].
    Ready(String),
    UpToDate,
    Failed(String),
}

impl Status {
    /// One line for Settings.
    pub fn describe(&self) -> String {
        match self {
            Status::Idle => String::new(),
            Status::Checking => "Checking for updates…".into(),
            Status::Downloading(version) => format!("Downloading {version}…"),
            Status::Ready(version) => format!("Version {version} is ready to install"),
            Status::UpToDate => "Lightweight Excalidraw is up to date".into(),
            Status::Failed(message) => message.clone(),
        }
    }
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(target_os = "macos")]
pub use mac::{available, check, install, install_now, status};

#[cfg(not(target_os = "macos"))]
mod other {
    use super::Status;

    pub fn available() -> bool {
        false
    }
    pub fn status() -> Status {
        Status::Idle
    }
    pub fn check() {}
    pub fn install_now() {}
}
#[cfg(not(target_os = "macos"))]
pub use other::{available, check, install_now, status};

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;

    use block2::{DynBlock, RcBlock};
    use eframe::egui;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_foundation::{NSBundle, NSObject, NSObjectProtocol, NSString};

    use super::Status;

    /// `SUNoUpdateError`: Sparkle reports "no update" as an aborted cycle too.
    const NO_UPDATE: isize = 1001;

    struct Updater {
        /// `SPUUpdater`, owned by the controller, which lives for the rest of the process.
        updater: Retained<AnyObject>,
        status: Status,
        /// Sparkle's immediate-installation block, once an update is downloaded.
        install: Option<RcBlock<dyn Fn()>>,
        ctx: egui::Context,
    }

    // Sparkle calls its delegate on the main thread, and egui runs there too.
    thread_local! {
        static UPDATER: RefCell<Option<Updater>> = const { RefCell::new(None) };
    }

    fn set_status(status: Status) {
        UPDATER.with_borrow_mut(|u| {
            if let Some(u) = u {
                u.status = status;
                u.ctx.request_repaint();
            }
        });
    }

    fn version_of(item: &AnyObject) -> String {
        // SAFETY: `item` is an SUAppcastItem; displayVersionString returns a non-null NSString.
        let version: Retained<NSString> = unsafe { msg_send![item, displayVersionString] };
        version.to_string()
    }

    fn describe(error: &AnyObject) -> String {
        // SAFETY: `error` is an NSError.
        let text: Retained<NSString> = unsafe { msg_send![error, localizedDescription] };
        text.to_string()
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements and the delegate does not implement Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "LightweightExcalidrawUpdaterDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        // The optional SPUUpdaterDelegate methods the app uses. Sparkle checks with
        // respondsToSelector:, so the protocol itself need not be declared.
        impl Delegate {
            #[unsafe(method(updater:didFindValidUpdate:))]
            fn found(&self, _updater: &AnyObject, item: &AnyObject) {
                set_status(Status::Downloading(version_of(item)));
            }

            #[unsafe(method(updaterDidNotFindUpdate:))]
            fn not_found(&self, _updater: &AnyObject) {
                set_status(Status::UpToDate);
            }

            #[unsafe(method(updater:willInstallUpdateOnQuit:immediateInstallationBlock:))]
            fn ready(&self, _updater: &AnyObject, item: &AnyObject, install: &DynBlock<dyn Fn()>) -> Bool {
                let version = version_of(item);
                UPDATER.with_borrow_mut(|u| {
                    if let Some(u) = u {
                        u.install = Some(install.copy());
                        u.status = Status::Ready(version);
                        u.ctx.request_repaint();
                    }
                });
                // The app offers the update itself: Sparkle shows nothing.
                Bool::YES
            }

            #[unsafe(method(updater:failedToDownloadUpdate:error:))]
            fn download_failed(&self, _updater: &AnyObject, _item: &AnyObject, error: &AnyObject) {
                set_status(Status::Failed(describe(error)));
            }

            #[unsafe(method(updater:didAbortWithError:))]
            fn aborted(&self, _updater: &AnyObject, error: &AnyObject) {
                // SAFETY: `error` is an NSError.
                let code: isize = unsafe { msg_send![error, code] };
                if code == NO_UPDATE {
                    set_status(Status::UpToDate);
                } else {
                    set_status(Status::Failed(describe(error)));
                }
            }
        }
    );

    /// Starts Sparkle if this bundle embeds it. Call once, on the main thread, at launch.
    pub fn install(ctx: &egui::Context) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSBundle::mainBundle();
        if app.objectForInfoDictionaryKey(&NSString::from_str("SUFeedURL")).is_none() {
            return;
        }
        let Some(frameworks) = app.privateFrameworksPath() else { return };
        let path = format!("{frameworks}/Sparkle.framework");
        let Some(framework) = NSBundle::bundleWithPath(&NSString::from_str(&path)) else { return };
        // SAFETY: loads only the embedded framework from the app's own signed bundle, on the main
        // thread. Sparkle 2's designated initializer takes a BOOL and two nullable delegates; the
        // controller holds the updater delegate weakly, so both live for the rest of the process.
        unsafe {
            if !framework.load() {
                eprintln!("Could not load the bundled Sparkle updater");
                return;
            }
            let Some(class) = AnyClass::get(c"SPUStandardUpdaterController") else { return };
            let delegate: Retained<Delegate> = msg_send![Delegate::alloc(mtm), init];
            let controller: objc2::rc::Allocated<AnyObject> = msg_send![class, alloc];
            let controller: Retained<AnyObject> = msg_send![controller, initWithStartingUpdater: false,
                updaterDelegate: &*delegate, userDriverDelegate: None::<&AnyObject>];
            let updater: Retained<AnyObject> = msg_send![&controller, updater];
            std::mem::forget(delegate);
            UPDATER.with_borrow_mut(|u| {
                *u = Some(Updater { updater, status: Status::Idle, install: None, ctx: ctx.clone() });
            });
            // Started only now, so a delegate call finds the state in place.
            let _: () = msg_send![&controller, startUpdater];
            std::mem::forget(controller);
        }
    }

    pub fn available() -> bool {
        UPDATER.with_borrow(Option::is_some)
    }

    pub fn status() -> Status {
        UPDATER.with_borrow(|u| u.as_ref().map(|u| u.status.clone()).unwrap_or_default())
    }

    /// Checks now, without any Sparkle window: the result shows in [`status`]. Does nothing while
    /// a check or download is under way, or once an update is ready.
    pub fn check() {
        let updater = UPDATER.with_borrow_mut(|u| {
            let u = u.as_mut()?;
            let busy = matches!(u.status, Status::Checking | Status::Downloading(_) | Status::Ready(_));
            // SAFETY: `updater` is an SPUUpdater; sessionInProgress is a BOOL property.
            let session: bool = unsafe { msg_send![&u.updater, sessionInProgress] };
            if busy || session {
                return None;
            }
            u.status = Status::Checking;
            u.ctx.request_repaint();
            Some(u.updater.clone())
        });
        // Outside the borrow: Sparkle may call the delegate, which updates the status, from here.
        if let Some(updater) = updater {
            // SAFETY: `updater` is an SPUUpdater that was started at launch.
            unsafe {
                let _: () = msg_send![&updater, checkForUpdatesInBackground];
            }
        }
    }

    /// Installs the downloaded update and relaunches. The caller saves every tab first.
    pub fn install_now() {
        // Take the block out first: Sparkle quits the app from inside it.
        let install = UPDATER.with_borrow_mut(|u| u.as_mut().and_then(|u| u.install.take()));
        if let Some(install) = install {
            install.call(());
        }
    }
}
