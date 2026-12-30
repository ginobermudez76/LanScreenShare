//! Windows-only WASAPI plumbing shared by capture and playback.
//!
//! COM is initialized per worker thread and every COM interface stays inside
//! the thread that created it; the helpers here are only used from those
//! threads.

pub(crate) mod capture;
pub(crate) mod microphone;
pub(crate) mod playback;

use std::time::SystemTime;

use windows::Win32::Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0};
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{GUID, PCWSTR};

use crate::convert::{self, AudioFormatSpec};

/// `WAVE_FORMAT_EXTENSIBLE`.
pub(crate) const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

/// `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT`.
pub(crate) const IEEE_FLOAT_SUBFORMAT: GUID =
    GUID::from_u128(0x0000_0003_0000_0010_8000_00aa_0038_9b71);

/// RAII guard for a COM apartment on the current thread.
pub(crate) struct ComApartment {
    uninitialize: bool,
}

impl ComApartment {
    /// Initializes a multithreaded apartment (the reference runs its audio
    /// work on MTA thread-pool threads).
    #[allow(unsafe_code)] // Win32 COM FFI
    pub(crate) fn initialize_mta() -> Result<Self, String> {
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            Ok(Self { uninitialize: true })
        } else if result == RPC_E_CHANGED_MODE {
            // Already initialized in another mode: use it, but do not
            // balance a call we did not make.
            Ok(Self {
                uninitialize: false,
            })
        } else {
            Err(format!("CoInitializeEx failed with 0x{:08X}", result.0))
        }
    }
}

impl Drop for ComApartment {
    #[allow(unsafe_code)] // Win32 COM FFI
    fn drop(&mut self) {
        if self.uninitialize {
            unsafe { CoUninitialize() };
        }
    }
}

/// Owned auto-reset Win32 event used by WASAPI event-driven streams.
pub(crate) struct AudioEvent(HANDLE);

impl AudioEvent {
    /// Creates a non-signaled auto-reset event.
    #[allow(unsafe_code)] // Win32 FFI
    pub(crate) fn create() -> Result<Self, String> {
        unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
            .map(Self)
            .map_err(|error| format!("CreateEventW failed: {error}"))
    }

    /// Raw handle for `IAudioClient::SetEventHandle`.
    pub(crate) fn handle(&self) -> HANDLE {
        self.0
    }

    /// Waits up to `timeout_ms`; returns whether the event was signaled.
    #[allow(unsafe_code)] // Win32 FFI
    pub(crate) fn wait(&self, timeout_ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, timeout_ms) }.0 == WAIT_OBJECT_0.0
    }
}

impl Drop for AudioEvent {
    #[allow(unsafe_code)] // Win32 FFI
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Owns a `WAVEFORMATEX` allocated by `IAudioClient::GetMixFormat`.
pub(crate) struct MixFormat(pub(crate) *mut WAVEFORMATEX);

impl Drop for MixFormat {
    #[allow(unsafe_code)] // Win32 COM memory
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

/// Current time in Unix milliseconds, the chunk timestamp of the reference.
pub(crate) fn now_millis() -> i64 {
    convert::unix_millis(SystemTime::now())
}

/// Builds a `WAVEFORMATEXTENSIBLE` for a float format.
///
/// Used for process loopback, which takes an explicit format instead of the
/// device mix format (2 channels, 32-bit float, front left/right mask).
pub(crate) fn wave_format_extensible(format: AudioFormatSpec) -> WAVEFORMATEXTENSIBLE {
    debug_assert!(format.is_float);
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE,
            nChannels: format.channels,
            nSamplesPerSec: format.sample_rate,
            nAvgBytesPerSec: format.bytes_per_second(),
            nBlockAlign: format.block_align(),
            wBitsPerSample: format.bits_per_sample,
            cbSize: 22,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: format.bits_per_sample,
        },
        dwChannelMask: 0x3, // SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT
        SubFormat: IEEE_FLOAT_SUBFORMAT,
    }
}

/// Pointer to the leading `WAVEFORMATEX` of an extensible format.
///
/// Takes the address through a raw pointer so no reference to a packed field
/// is ever created.
pub(crate) fn format_ptr(format: &WAVEFORMATEXTENSIBLE) -> *const WAVEFORMATEX {
    (&raw const *format).cast()
}

/// Reads a device mix format into the platform-independent description.
///
/// # Safety
///
/// `format` must be a valid pointer returned by `IAudioClient::GetMixFormat`
/// and still owned by the caller.
#[allow(unsafe_code)] // Win32 FFI: reads the structure behind GetMixFormat
pub(crate) unsafe fn read_mix_format(
    format: *const WAVEFORMATEX,
) -> Result<AudioFormatSpec, String> {
    if format.is_null() {
        return Err("GetMixFormat returned a null format".to_owned());
    }
    let base = unsafe { &*format };
    let is_float = if base.wFormatTag == 3 {
        true
    } else if base.wFormatTag == WAVE_FORMAT_EXTENSIBLE {
        let extensible = unsafe { &*format.cast::<WAVEFORMATEXTENSIBLE>() };
        // Read the packed, Copy field by value: comparing it directly would
        // create a misaligned reference.
        let subformat = extensible.SubFormat;
        subformat == IEEE_FLOAT_SUBFORMAT
    } else {
        false
    };
    Ok(AudioFormatSpec {
        sample_rate: base.nSamplesPerSec,
        channels: base.nChannels.max(1),
        bits_per_sample: base.wBitsPerSample,
        is_float,
    })
}

/// Copies a WASAPI buffer into a Rust slice.
///
/// # Safety
///
/// `source` must point to at least `length` readable bytes and `destination`
/// to at least `length` writable bytes that do not overlap.
#[allow(unsafe_code)] // Win32 audio buffer copy
pub(crate) unsafe fn copy_buffer(source: *const u8, destination: *mut u8, length: usize) {
    unsafe { std::ptr::copy_nonoverlapping(source, destination, length) };
}
