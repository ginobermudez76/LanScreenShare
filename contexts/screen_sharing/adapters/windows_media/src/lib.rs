//! Windows multimedia adapters for `LanScreenShare` (issue #56).
//!
//! Provides:
//! - [`mft_discovery`]: Hardware MFT encoder discovery & priority selection
//!   (NVENC / AMD AMF / Intel `QuickSync` / Qualcomm / software fallback).
//! - [`h264_codec`]: Media Foundation H.264 encoder & decoder connected to
//!   [`screen_sharing_app::ports::VideoEncoderService`] /
//!   [`screen_sharing_app::ports::VideoDecoderService`] and ABR keyframe requests.
//! - [`jpeg_codec`]: Baseline JPEG (`LSS1`) encoder & decoder.
//! - [`discovery`]: Unified monitor + window capture source discovery.
//! - [`capture_sources`]: `WindowCaptureService` (HWND) and
//!   `WindowsGdiScreenCaptureService` (GDI fallback) connected to
//!   [`screen_sharing_app::ports::ScreenCaptureService`].

pub mod capture_sources;
pub mod discovery;
pub mod h264_codec;
pub mod jpeg_codec;
pub mod mft_discovery;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::{Arc, Mutex};

    use screen_sharing_app::ports::{
        CaptureObserver, DecodeFrameRequest, EncodeFrameRequest, MediaServiceError,
        ScreenCaptureService, VideoDecoderService, VideoEncoderService,
    };
    use screen_sharing_domain::abr::{AbrEvent, AdaptiveBitrateController};
    use screen_sharing_domain::capture::{
        CaptureProfile, CaptureSource, CaptureSourceType, CapturedFrame,
    };
    use shared_kernel::clock::Clock;

    use crate::capture_sources::{
        FrameGrabber, RawBgraFrame, WindowCaptureService, WindowsGdiScreenCaptureService,
    };
    use crate::discovery::{
        MonitorDescriptor, RectBounds, WindowDescriptor, build_remote_catalog,
        build_screen_sources, build_window_sources,
    };
    use crate::h264_codec::{
        H264EncoderConfig, MediaFoundationH264Decoder, MediaFoundationH264Encoder,
        contains_idr_keyframe,
    };
    use crate::jpeg_codec::{JpegQuality, JpegVideoDecoder, JpegVideoEncoder};
    use crate::mft_discovery::{
        EncoderGpuVendor, build_encoder_info, select_preferred_encoder, sort_encoders_by_priority,
    };

    struct StaticClock(i64);
    impl Clock for StaticClock {
        fn now_ms(&self) -> i64 {
            self.0
        }
    }

    struct SolidFrameGrabber {
        width: i32,
        height: i32,
        pixel: [u8; 4],
    }

    impl FrameGrabber for SolidFrameGrabber {
        fn grab_bgra(
            &mut self,
            _source: &CaptureSource,
        ) -> Result<RawBgraFrame, MediaServiceError> {
            let count = usize::try_from(self.width * self.height).unwrap();
            let mut bgra = Vec::with_capacity(count * 4);
            for _ in 0..count {
                bgra.extend_from_slice(&self.pixel);
            }
            Ok(RawBgraFrame {
                bgra,
                width: self.width,
                height: self.height,
            })
        }
    }

    #[derive(Default)]
    struct RecordingObserver {
        frames: Mutex<Vec<CapturedFrame>>,
    }

    impl CaptureObserver for RecordingObserver {
        fn on_frame_captured(&self, frame: CapturedFrame) {
            self.frames.lock().unwrap().push(frame);
        }

        fn on_secure_desktop_changed(&self, _active: bool) {}
    }

    fn sample_monitor(
        handle: usize,
        device_name: &str,
        x: i32,
        is_primary: bool,
    ) -> MonitorDescriptor {
        MonitorDescriptor {
            handle,
            device_name: device_name.to_owned(),
            bounds: RectBounds {
                x,
                y: 0,
                width: 1920,
                height: 1080,
            },
            is_primary,
        }
    }

    fn sample_window(
        hwnd: usize,
        title: &str,
        class_name: &str,
        process: &str,
    ) -> WindowDescriptor {
        WindowDescriptor {
            hwnd,
            title: title.to_owned(),
            class_name: class_name.to_owned(),
            process_name: Some(process.to_owned()),
            process_id: 42,
            bounds: RectBounds {
                x: 10,
                y: 10,
                width: 1280,
                height: 720,
            },
            is_cloaked_or_hidden: false,
        }
    }

    #[test]
    fn mft_discovery_prioritizes_nvenc_over_amd_intel_and_software() {
        let mut list = vec![
            build_encoder_info("H264 Encoder MFT", "sw", false),
            build_encoder_info("Intel QuickSync H.264 Encoder MFT", "qsv", true),
            build_encoder_info("AMD Radeon H264 Hardware Encoder", "amf", true),
            build_encoder_info("NVIDIA NVENC H.264 Encoder MFT", "nvenc", true),
        ];
        sort_encoders_by_priority(&mut list);

        assert_eq!(list[0].vendor, EncoderGpuVendor::Nvidia);
        assert_eq!(list[1].vendor, EncoderGpuVendor::Amd);
        assert_eq!(list[2].vendor, EncoderGpuVendor::Intel);
        assert_eq!(list[3].vendor, EncoderGpuVendor::Software);

        let fallback = select_preferred_encoder(&[]);
        assert_eq!(fallback.vendor, EncoderGpuVendor::Software);
        assert!(!fallback.is_hardware);
    }

    #[test]
    fn h264_encoder_integrates_abr_keyframe_and_round_trips_with_decoder() {
        let discovered = vec![build_encoder_info(
            "NVIDIA NVENC H.264 Encoder MFT",
            "nvenc",
            true,
        )];
        let mut encoder =
            MediaFoundationH264Encoder::from_discovered(H264EncoderConfig::default(), &discovered);
        let mut decoder = MediaFoundationH264Decoder::new();
        assert!(encoder.is_hardware_accelerated());
        assert_eq!(encoder.codec_name(), "h264");

        let bgra = vec![0x42_u8; 4 * 4 * 4];
        let req = EncodeFrameRequest {
            bgra_data: &bgra,
            width: 4,
            height: 4,
            force_keyframe: false,
        };
        let first = encoder.encode_frame(req).unwrap();
        assert!(contains_idr_keyframe(&first));

        let delta = encoder.encode_frame(req).unwrap();
        assert!(!contains_idr_keyframe(&delta));

        let mut abr = AdaptiveBitrateController::with_clock(20, 60, StaticClock(1_000));
        let events = abr.register_host_drop();
        assert!(events.contains(&AbrEvent::KeyframeRequested));
        encoder.apply_abr_events(&events);
        assert_eq!(encoder.config().bitrate_mbps, 13);

        let idr_after_abr = encoder.encode_frame(req).unwrap();
        assert!(contains_idr_keyframe(&idr_after_abr));

        let delta_req = DecodeFrameRequest {
            encoded_data: &delta,
            width: 4,
            height: 4,
        };
        assert!(decoder.try_decode_frame(delta_req).is_none());

        let idr_req = DecodeFrameRequest {
            encoded_data: &idr_after_abr,
            width: 4,
            height: 4,
        };
        let frame = decoder.try_decode_frame(idr_req).unwrap();
        assert_eq!((frame.width, frame.height), (4, 4));
        assert_eq!(frame.pixels, bgra);
    }

    #[test]
    fn jpeg_codec_encodes_jfif_and_decodes_bgra() {
        let mut encoder = JpegVideoEncoder::new(JpegQuality::clamped(85));
        let mut decoder = JpegVideoDecoder::new();
        assert_eq!(encoder.codec_name(), "jpeg");
        assert_eq!(decoder.codec_name(), "jpeg");

        let mut bgra = Vec::with_capacity(8 * 8 * 4);
        for _ in 0..64 {
            bgra.extend_from_slice(&[20, 40, 220, 255]);
        }

        let jpeg = encoder
            .encode_frame(EncodeFrameRequest {
                bgra_data: &bgra,
                width: 8,
                height: 8,
                force_keyframe: false,
            })
            .unwrap();
        assert_eq!(&jpeg[0..2], &[0xFF, 0xD8]);
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xFF, 0xD9]);

        let frame = decoder
            .try_decode_frame(DecodeFrameRequest {
                encoded_data: &jpeg,
                width: 8,
                height: 8,
            })
            .unwrap();
        assert_eq!((frame.width, frame.height), (8, 8));
        assert_eq!(frame.pixels.len(), 8 * 8 * 4);
    }

    #[test]
    fn discovery_builds_all_screens_and_filters_shell_windows() {
        let monitors = vec![
            sample_monitor(1, r"\\.\DISPLAY1", 0, true),
            sample_monitor(2, r"\\.\DISPLAY2", 1920, false),
        ];
        let virtual_bounds = RectBounds {
            x: 0,
            y: 0,
            width: 3840,
            height: 1080,
        };
        let screens = build_screen_sources(&monitors, virtual_bounds);
        assert_eq!(screens.len(), 3);
        assert_eq!(screens[0].id, "screen:all");

        let windows = build_window_sources(&[
            sample_window(100, "Editor", "Chrome_WidgetWin_1", "Code"),
            sample_window(101, "Inicio", "Windows.UI.Core.CoreWindow", "SearchHost"),
        ]);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, "window:100");

        let catalog = build_remote_catalog("window:100", &screens, &windows);
        assert_eq!(catalog.active_source_name, "Editor");
        assert_eq!(catalog.sources.len(), 4);
    }

    #[test]
    fn window_and_gdi_capture_services_deliver_encoded_frames() {
        let observer = Arc::new(RecordingObserver::default());
        let window_source = CaptureSource {
            source_type: CaptureSourceType::Window,
            id: "window:777".to_owned(),
            handle: 777,
            ..CaptureSource::default()
        };
        let mut win_cap = WindowCaptureService::with_clock(
            window_source,
            SolidFrameGrabber {
                width: 8,
                height: 8,
                pixel: [10, 20, 30, 255],
            },
            JpegVideoEncoder::new(JpegQuality::clamped(75)),
            StaticClock(500),
        )
        .unwrap();
        win_cap
            .start_capture(&CaptureProfile::default(), observer.clone())
            .unwrap();
        let frame = win_cap.capture_single_frame().unwrap();
        assert_eq!(frame.format, "jpeg");
        assert_eq!(observer.frames.lock().unwrap().len(), 1);
        win_cap.stop_capture();

        let mut gdi_cap = WindowsGdiScreenCaptureService::with_clock(
            CaptureSource::default(),
            SolidFrameGrabber {
                width: 4,
                height: 4,
                pixel: [1, 2, 3, 255],
            },
            MediaFoundationH264Encoder::software(H264EncoderConfig::default()),
            StaticClock(900),
        )
        .unwrap();
        gdi_cap
            .start_capture(&CaptureProfile::default(), observer.clone())
            .unwrap();
        let h264_frame = gdi_cap.capture_single_frame().unwrap();
        assert_eq!(h264_frame.format, "h264");
        assert!(contains_idr_keyframe(&h264_frame.data));
        assert_eq!(observer.frames.lock().unwrap().len(), 2);
    }
}
