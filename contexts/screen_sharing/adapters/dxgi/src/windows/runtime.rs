//! Capture-thread runtime: COM apartment, MMCSS priority and sleeps.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, GetCurrentThread,
    SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::core::PCWSTR;

/// Sleeps in short slices so `stop_capture` can join quickly.
///
/// The reference sleeps the whole frame interval; slicing keeps the same
/// pacing while letting a stop request interrupt a 1 FPS wait.
pub(crate) fn sleep_interruptible(duration: Duration, running: &AtomicBool) {
    const STEP: Duration = Duration::from_millis(10);

    let mut remaining = duration;
    while remaining > Duration::ZERO && running.load(Ordering::SeqCst) {
        let slice = remaining.min(STEP);
        std::thread::sleep(slice);
        remaining = remaining.saturating_sub(slice);
    }
}

/// Balances `CoInitializeEx` on the capture thread.
pub(crate) struct ComGuard {
    initialized: bool,
}

impl ComGuard {
    /// Initializes a multithreaded apartment when possible.
    pub(crate) fn new() -> Self {
        #[allow(unsafe_code)] // Win32 FFI
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            initialized: result.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.initialized {
            #[allow(unsafe_code)] // Win32 FFI
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Raises the capture thread priority and registers it with MMCSS.
///
/// The reference also raises the whole process to `High` priority; a library
/// adapter deliberately does not change process-wide state.
pub(crate) struct MmcssGuard {
    handle: Option<HANDLE>,
}

impl MmcssGuard {
    /// Registers for `DisplayPostProcessing`; all failures are best effort.
    pub(crate) fn new() -> Self {
        #[allow(unsafe_code)] // Win32 FFI
        let handle = unsafe {
            drop(SetThreadPriority(
                GetCurrentThread(),
                THREAD_PRIORITY_HIGHEST,
            ));

            let mut task_index = 0_u32;
            let task_name: Vec<u16> = "DisplayPostProcessing\0".encode_utf16().collect();
            AvSetMmThreadCharacteristicsW(PCWSTR(task_name.as_ptr()), &raw mut task_index).ok()
        };
        Self { handle }
    }
}

impl Drop for MmcssGuard {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            #[allow(unsafe_code)] // Win32 FFI
            unsafe {
                drop(AvRevertMmThreadCharacteristics(handle));
            }
        }
    }
}
