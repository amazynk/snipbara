//! Opening Snipbara when someone logs in. macOS keeps the setting, and people
//! can change it in System Settings, so ask it every time.
use anyhow::{Context, Result, bail};
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool},
};
use objc2_foundation::NSError;

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Login {
    Off,
    On,
    /// Turned on here, but blocked in System Settings.
    Blocked,
}

fn service() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"SMAppService")?;
    // SAFETY: a class property without arguments that returns an object.
    unsafe { msg_send![class, mainAppService] }
}

pub fn state() -> Login {
    let status: isize = service().map_or(0, |s| {
        // SAFETY: SMAppServiceStatus is an NSInteger.
        unsafe { msg_send![&s, status] }
    });
    match status {
        1 => Login::On,
        2 => Login::Blocked,
        _ => Login::Off,
    }
}

pub fn set(on: bool) -> Result<()> {
    let service = service().context("This macOS version can’t open apps at login")?;
    let mut error: Option<Retained<NSError>> = None;
    // SAFETY: both methods take an NSError out parameter and return a BOOL.
    let done: Bool = unsafe {
        if on {
            msg_send![&service, registerAndReturnError: &mut error]
        } else {
            msg_send![&service, unregisterAndReturnError: &mut error]
        }
    };
    if !done.as_bool() && !(on && state() == Login::Blocked) {
        match error {
            Some(e) => bail!("macOS refused: {}", e.localizedDescription()),
            None => bail!("macOS refused to change this"),
        }
    }
    Ok(())
}

/// Whether macOS just opened us because someone logged in.
pub fn launched() -> bool {
    const LAUNCH: u32 = u32::from_be_bytes(*b"oapp");
    const DATA: u32 = u32::from_be_bytes(*b"prdt");
    const LOGIN: u32 = u32::from_be_bytes(*b"lgit");
    let Some(class) = AnyClass::get(c"NSAppleEventManager") else {
        return false;
    };
    // SAFETY: Foundation documents these selectors with FourCharCode
    // arguments and results. Sending to a missing object is avoided.
    unsafe {
        let manager: Option<Retained<AnyObject>> = msg_send![class, sharedAppleEventManager];
        let event: Option<Retained<AnyObject>> =
            manager.and_then(|m| msg_send![&m, currentAppleEvent]);
        let Some(event) = event else {
            return false;
        };
        let id: u32 = msg_send![&event, eventID];
        let data: Option<Retained<AnyObject>> = msg_send![&event, paramDescriptorForKeyword: DATA];
        let kind: u32 = data.map_or(0, |d| msg_send![&d, enumCodeValue]);
        id == LAUNCH && kind == LOGIN
    }
}
