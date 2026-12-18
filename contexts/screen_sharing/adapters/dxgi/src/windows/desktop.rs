//! Win32 input-desktop detection and switching for the capture thread.

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, GetThreadDesktop,
    GetUserObjectInformationW, HDESK, OpenInputDesktop, SetThreadDesktop, UOI_NAME,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::core::Error;

use crate::desktop::{
    DESKTOP_DEFAULT, DesktopSwitchOutcome, classify_attach_failure, is_secure_desktop_name,
};

const DESKTOP_ALL_ACCESS: u32 = 0x01FF;
const DESKTOP_READOBJECTS: u32 = 0x0001;
const DESKTOP_SWITCHDESKTOP: u32 = 0x0100;

/// Result of attaching the capture thread to the input desktop.
pub(crate) struct DesktopAttachment {
    pub(crate) attached: bool,
    pub(crate) is_secure: bool,
    #[allow(dead_code)]
    pub(crate) outcome: DesktopSwitchOutcome,
}

/// Tries to switch the calling thread to the currently active input desktop.
///
/// Port of `WindowsDesktopManager.TryAttachThreadToInputDesktopDetailed`.
pub(crate) fn attach_to_input_desktop() -> DesktopAttachment {
    #[allow(unsafe_code)] // Win32 FFI
    let opened = unsafe {
        OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(DESKTOP_ALL_ACCESS),
        )
    };

    match opened {
        Ok(desktop) => {
            let name = desktop_name(desktop).unwrap_or_else(|| DESKTOP_DEFAULT.to_owned());
            let is_secure = is_secure_desktop_name(&name);

            let already_attached = current_thread_desktop_name()
                .is_some_and(|current| current.eq_ignore_ascii_case(&name));

            let (attached, outcome) = if already_attached {
                (true, DesktopSwitchOutcome::AlreadyAttached)
            } else {
                #[allow(unsafe_code)] // Win32 FFI
                match unsafe { SetThreadDesktop(desktop) } {
                    Ok(()) => (true, DesktopSwitchOutcome::Attached),
                    Err(error) => (false, classify_attach_failure(win32_code(&error))),
                }
            };

            #[allow(unsafe_code)] // Win32 FFI
            unsafe {
                drop(CloseDesktop(desktop));
            }

            DesktopAttachment {
                attached,
                is_secure,
                outcome,
            }
        }
        Err(error) => {
            let code = win32_code(&error);
            if code == ERROR_ACCESS_DENIED.0 {
                DesktopAttachment {
                    attached: false,
                    is_secure: true,
                    outcome: DesktopSwitchOutcome::AccessDenied,
                }
            } else {
                DesktopAttachment {
                    attached: false,
                    is_secure: false,
                    outcome: classify_attach_failure(code),
                }
            }
        }
    }
}

/// Whether the active input desktop is Winlogon or the screen saver.
///
/// Port of `WindowsDesktopManager.IsActiveDesktopSecure`.
pub(crate) fn is_active_desktop_secure() -> bool {
    #[allow(unsafe_code)] // Win32 FFI
    let opened = unsafe {
        OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(DESKTOP_READOBJECTS | DESKTOP_SWITCHDESKTOP),
        )
    };

    match opened {
        Ok(desktop) => {
            let secure = desktop_name(desktop).is_some_and(|name| is_secure_desktop_name(&name));
            #[allow(unsafe_code)] // Win32 FFI
            unsafe {
                drop(CloseDesktop(desktop));
            }
            secure
        }
        // A secure desktop we cannot even open reports access denied.
        Err(error) => win32_code(&error) == ERROR_ACCESS_DENIED.0,
    }
}

fn current_thread_desktop_name() -> Option<String> {
    #[allow(unsafe_code)] // Win32 FFI
    let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) }.ok()?;
    // The handle returned by GetThreadDesktop is owned by the thread.
    desktop_name(desktop)
}

fn desktop_name(desktop: HDESK) -> Option<String> {
    let mut needed = 0_u32;
    #[allow(unsafe_code)] // Win32 FFI
    let first = unsafe {
        GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, None, 0, Some(&raw mut needed))
    };
    drop(first);
    if needed == 0 {
        return None;
    }

    let mut buffer = vec![0_u16; usize::try_from(needed / 2).ok()?.saturating_add(1)];
    let length = u32::try_from(buffer.len().saturating_mul(2)).unwrap_or(0);
    #[allow(unsafe_code)] // Win32 FFI
    let read = unsafe {
        GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_NAME,
            Some(buffer.as_mut_ptr().cast()),
            length,
            Some(&raw mut needed),
        )
    };
    read.ok()?;

    let end = buffer
        .iter()
        .position(|&character| character == 0)
        .unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end]))
}

fn win32_code(error: &Error) -> u32 {
    error.code().0.unsigned_abs() & 0xFFFF
}
