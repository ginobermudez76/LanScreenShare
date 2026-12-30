//! Port of `LanScreenShare.Media.HardwareMftEncoderDiscovery`.
//!
//! Categorizes and prioritizes Windows Media Foundation H.264 encoder MFTs
//! (NVENC, AMD AMF, Intel `QuickSync`, Qualcomm, other DX12/hardware, and the
//! Microsoft software fallback).

/// Hardware or software vendor family for a Media Foundation H.264 encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncoderGpuVendor {
    /// CPU-based Microsoft H.264 software encoder.
    Software,
    /// NVIDIA NVENC hardware encoder.
    Nvidia,
    /// AMD Radeon / AMF hardware encoder.
    Amd,
    /// Intel `QuickSync` Video hardware encoder.
    Intel,
    /// Qualcomm / Snapdragon hardware encoder.
    Qualcomm,
    /// Generic DX12 or other hardware encoder.
    OtherHardware,
}

/// Metadata describing one discovered Media Foundation H.264 encoder MFT.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MftEncoderInfo {
    /// Raw MFT friendly name reported by Media Foundation.
    pub friendly_name: String,
    /// User-facing label shown in telemetry and UI.
    pub display_name: String,
    /// Whether encoding runs on GPU/hardware acceleration.
    pub is_hardware: bool,
    /// Whether the MFT uses asynchronous Media Foundation activation.
    pub is_async: bool,
    /// Detected GPU vendor family.
    pub vendor: EncoderGpuVendor,
    /// MFT transform CLSID formatted as a canonical GUID string.
    pub clsid: String,
    /// Selection priority (higher wins).
    pub priority: i32,
}

/// Classification tuple returned by [`categorize_encoder`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MftEncoderClassification {
    /// Detected GPU vendor.
    pub vendor: EncoderGpuVendor,
    /// Whether this encoder is hardware-accelerated.
    pub is_hardware: bool,
    /// Localized display name matching the `.NET` reference.
    pub display_name: String,
    /// Selection priority.
    pub priority: i32,
}

/// Canonical CLSID of the built-in Microsoft H.264 software encoder MFT.
pub const CLSID_CMS_H264_ENCODER_MFT: &str = "6ca510d0-568d-4e22-8a2d-97254c7c59d8";

/// Classifies an MFT friendly name with the exact priorities from `.NET`.
#[must_use]
pub fn categorize_encoder(friendly_name: &str) -> MftEncoderClassification {
    let lower = friendly_name.to_ascii_lowercase();
    if matches_any(&lower, &["nvidia", "nvenc"]) {
        return MftEncoderClassification {
            vendor: EncoderGpuVendor::Nvidia,
            is_hardware: true,
            display_name: "GPU NVIDIA (NVENC)".to_owned(),
            priority: 100,
        };
    }
    if matches_any(&lower, &["amd", "radeon"]) {
        return MftEncoderClassification {
            vendor: EncoderGpuVendor::Amd,
            is_hardware: true,
            display_name: "GPU AMD (Radeon)".to_owned(),
            priority: 95,
        };
    }
    if matches_any(&lower, &["intel", "quicksync", "qsv"]) {
        return MftEncoderClassification {
            vendor: EncoderGpuVendor::Intel,
            is_hardware: true,
            display_name: "GPU Intel (QuickSync)".to_owned(),
            priority: 90,
        };
    }
    categorize_secondary_or_software(friendly_name, &lower)
}

fn categorize_secondary_or_software(friendly_name: &str, lower: &str) -> MftEncoderClassification {
    if matches_any(lower, &["qualcomm", "snapdragon"]) {
        return MftEncoderClassification {
            vendor: EncoderGpuVendor::Qualcomm,
            is_hardware: true,
            display_name: "GPU Qualcomm".to_owned(),
            priority: 85,
        };
    }
    if matches_any(lower, &["dx12", "hardware"]) {
        return MftEncoderClassification {
            vendor: EncoderGpuVendor::OtherHardware,
            is_hardware: true,
            display_name: format!("GPU ({friendly_name})"),
            priority: 70,
        };
    }
    MftEncoderClassification {
        vendor: EncoderGpuVendor::Software,
        is_hardware: false,
        display_name: "CPU (Software Microsoft)".to_owned(),
        priority: 10,
    }
}

fn matches_any(text: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|pattern| text.contains(pattern))
}

/// Builds a classified [`MftEncoderInfo`] from raw MFT attributes.
#[must_use]
pub fn build_encoder_info(friendly_name: &str, clsid: &str, is_async: bool) -> MftEncoderInfo {
    let class = categorize_encoder(friendly_name);
    MftEncoderInfo {
        friendly_name: friendly_name.to_owned(),
        display_name: class.display_name,
        is_hardware: class.is_hardware,
        is_async,
        vendor: class.vendor,
        clsid: clsid.to_owned(),
        priority: class.priority,
    }
}

/// Returns the default Microsoft software H.264 encoder descriptor.
#[must_use]
pub fn software_fallback_encoder() -> MftEncoderInfo {
    build_encoder_info("H264 Encoder MFT", CLSID_CMS_H264_ENCODER_MFT, false)
}

/// Sorts discovered encoders from highest to lowest priority.
pub fn sort_encoders_by_priority(encoders: &mut [MftEncoderInfo]) {
    encoders.sort_by_key(|encoder| std::cmp::Reverse(encoder.priority));
}

/// Selects the highest-priority encoder, or falls back to the Microsoft software MFT.
#[must_use]
pub fn select_preferred_encoder(encoders: &[MftEncoderInfo]) -> MftEncoderInfo {
    encoders
        .iter()
        .max_by_key(|encoder| encoder.priority)
        .cloned()
        .unwrap_or_else(software_fallback_encoder)
}
