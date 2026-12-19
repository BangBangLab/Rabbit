//! Narrow AppKit bridge. Only this crate needs Objective-C callbacks.
//! Register for the Open Documents Apple event without replacing winit's
//! application delegate, which also owns the window event loop.
#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use block2::RcBlock;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_app_kit::{NSApplicationWillFinishLaunchingNotification, NSWorkspace};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSBundle, NSError, NSNotification,
    NSNotificationCenter, NSObject, NSObjectProtocol, ns_string,
};
use objc2_uniform_type_identifiers::UTType;
use std::path::PathBuf;

const CORE: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

struct Handler(Box<dyn Fn(PathBuf)>);

define_class!(
    // SAFETY: NSObject has no subclass invariants. Both callbacks are
    // delivered on the AppKit main thread and use the documented signatures.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Handler]
    #[name = "RabbitDocumentReceiver"]
    struct Receiver;

    unsafe impl NSObjectProtocol for Receiver {}

    impl Receiver {
        #[unsafe(method(rabbitWillLaunch:))]
        fn will_launch(&self, _: &NSNotification) {
            // SAFETY: The selector below is implemented on this same class.
            unsafe {
                NSAppleEventManager::sharedAppleEventManager()
                    .setEventHandler_andSelector_forEventClass_andEventID(
                        self, sel!(rabbitOpen:reply:), CORE, OPEN_DOCUMENTS,
                    );
            }
        }

        #[unsafe(method(rabbitOpen:reply:))]
        fn open(&self, event: &NSAppleEventDescriptor, _: Option<&NSAppleEventDescriptor>) {
            if let Some(files) = event.paramDescriptorForKeyword(DIRECT_OBJECT) {
                // Apple event descriptor lists use one-based indexing.
                for i in 1..=files.numberOfItems() {
                    if let Some(url) = files.descriptorAtIndex(i).and_then(|item| item.fileURLValue())
                        && url.isFileURL()
                        && let Some(path) = url.to_file_path()
                        && path.is_absolute()
                    {
                        (self.ivars().0)(path);
                    }
                }
            }
        }
    }
);

/// Hold this guard across the event loop, including initial Finder launch.
pub struct OpenDocuments(Retained<Receiver>);

impl OpenDocuments {
    pub fn listen(callback: impl Fn(PathBuf) + 'static) -> Self {
        let mtm = MainThreadMarker::new().expect("Finder callbacks require the main thread");
        let receiver = Receiver::alloc(mtm).set_ivars(Handler(Box::new(callback)));
        // SAFETY: All instance variables are initialized before calling NSObject.init.
        let receiver: Retained<Receiver> = unsafe { msg_send![super(receiver), init] };
        // SAFETY: This observer implements the notification selector above,
        // and stays alive until Drop removes it on this same thread.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &receiver,
                sel!(rabbitWillLaunch:),
                Some(NSApplicationWillFinishLaunchingNotification),
                None,
            );
        }
        Self(receiver)
    }
}

impl Drop for OpenDocuments {
    fn drop(&mut self) {
        NSAppleEventManager::sharedAppleEventManager()
            .removeEventHandlerForEventClass_andEventID(CORE, OPEN_DOCUMENTS);
        // SAFETY: This is exactly the object registered in listen().
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(&self.0) };
    }
}

/// Ask Launch Services to change only the Markdown UTI. The user may decline.
pub fn request_default(done: impl Fn(bool) + Send + Sync + 'static) {
    let bundle = NSBundle::mainBundle();
    let Some(markdown) = UTType::typeWithIdentifier(ns_string!("net.daringfireball.markdown"))
    else {
        done(false);
        return;
    };
    let handler = RcBlock::new(move |error: *mut NSError| done(error.is_null()));
    NSWorkspace::sharedWorkspace().setDefaultApplicationAtURL_toOpenContentType_completionHandler(
        &bundle.bundleURL(),
        &markdown,
        Some(&handler),
    );
}
