//! Form-factor-agnostic FFI facade (`crates/ffi_bridge`) exposing the Rust
//! core to `apps/flutter_client` (ADR-004 & ADR-007).

pub mod api;
pub mod c_abi;
pub mod discovery;
pub mod dto;
pub mod facade;
pub mod identity;
pub mod mobile;
pub mod pairing;
pub mod rpc;
pub mod texture;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::time::{SystemTime, UNIX_EPOCH};

    use shared_kernel::settings::TransmissionPreset;
    use wireless_display_domain::mode::VirtualDisplayMode;

    use crate::dto::{CoreEvent, DevicePermissionsDto, TrustedDeviceDto};
    use crate::facade::{CoreFacade, FacadeError};
    use crate::texture::TextureBackend;

    fn temp_settings_path(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("lss_ffi_bridge_{label}_{nanos}"))
            .join("settings.json")
    }

    #[test]
    fn facade_persists_presets_and_emits_events() {
        let path = temp_settings_path("preset");
        let facade = CoreFacade::with_settings_path(path.clone());
        let mut rx = facade.subscribe();

        let updated = facade.apply_preset(TransmissionPreset::Speed).unwrap();
        assert_eq!(updated.bitrate_mbps, 3);
        assert!(matches!(
            rx.try_recv().unwrap(),
            CoreEvent::SettingsUpdated(s) if s.bitrate_mbps == 3
        ));

        let reloaded = CoreFacade::with_settings_path(path.clone());
        assert_eq!(reloaded.settings().bitrate_mbps, 3);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn facade_validates_manual_ip_and_computes_deterministic_sas() {
        let path = temp_settings_path("ip_sas");
        let facade = CoreFacade::with_settings_path(path);

        assert!(matches!(
            facade.add_manual_ip_target("not-an-ip", 5001),
            Err(FacadeError::InvalidIpAddress(_))
        ));
        let target = facade.add_manual_ip_target("192.168.1.42", 5001).unwrap();
        assert_eq!(target.ip_address, "192.168.1.42");

        let creds = device_trust_domain::sas::PairingCredentials {
            host_cert_der: b"host-cert-der",
            viewer_cert_der: b"viewer-cert-der",
            host_nonce: &[0x11_u8; 16],
            viewer_nonce: &[0x22_u8; 16],
        };
        let a = facade
            .compute_sas_challenge("Host", "SHA256:BBBB", &creds)
            .unwrap();
        let b = facade
            .compute_sas_challenge("Viewer", "SHA256:AAAA", &creds)
            .unwrap();
        assert_eq!(a.sas_code, b.sas_code);
        assert_eq!(a.sas_code.len(), 7);
    }

    #[test]
    fn facade_manages_trusted_devices_wireless_display_and_agpl_metadata() {
        let path = temp_settings_path("trust");
        let facade = CoreFacade::with_settings_path(path);

        facade.upsert_trusted_device(TrustedDeviceDto {
            fingerprint: "SHA256:1122".to_owned(),
            name: "Laptop".to_owned(),
            is_revoked: false,
            permissions: DevicePermissionsDto {
                allow_remote_control: false,
                allow_source_switch: false,
                allow_file_transfer: true,
                allow_clipboard_sync: false,
            },
        });
        facade
            .update_device_permissions(
                "SHA256:1122",
                DevicePermissionsDto {
                    allow_remote_control: true,
                    allow_source_switch: true,
                    allow_file_transfer: true,
                    allow_clipboard_sync: true,
                },
            )
            .unwrap();
        assert!(
            facade.list_trusted_devices()[0]
                .permissions
                .allow_remote_control
        );

        facade.revoke_device("SHA256:1122").unwrap();
        assert!(facade.list_trusted_devices()[0].is_revoked);

        let mode = VirtualDisplayMode {
            width: 2560,
            height: 1440,
            refresh_rate_hz: 120,
        };
        assert!(facade.start_wireless_display(mode).unwrap().active);
        assert!(!facade.stop_wireless_display().active);

        let bad_mode = VirtualDisplayMode {
            width: 100,
            height: 100,
            refresh_rate_hz: 10,
        };
        assert_eq!(
            facade.start_wireless_display(bad_mode),
            Err(FacadeError::UnsupportedDisplayMode)
        );

        let surface = facade.register_video_texture(TextureBackend::D3d11, 1920, 1080);
        assert_eq!(surface.width, 1920);
        assert_eq!(facade.corresponding_source().spdx_license, "AGPL-3.0-only");
    }

    #[test]
    fn json_rpc_dispatches_corresponding_source_and_manual_ip() {
        let source_raw = crate::rpc::dispatch_json_command(r#"{"op":"get_corresponding_source"}"#);
        assert!(source_raw.contains("AGPL-3.0-only"));

        let ip_raw = crate::rpc::dispatch_json_command(
            r#"{"op":"add_manual_ip","ip":"192.168.1.99","stream_port":5001}"#,
        );
        assert!(ip_raw.contains("192.168.1.99"));

        let listed_raw = crate::rpc::dispatch_json_command(r#"{"op":"list_discovered_devices"}"#);
        assert!(listed_raw.contains("192.168.1.99"));

        let bad_raw = crate::rpc::dispatch_json_command(
            r#"{"op":"add_manual_ip","ip":"bad-ip","stream_port":5001}"#,
        );
        assert!(bad_raw.contains(r#""ok":false"#));
    }

    #[test]
    fn json_rpc_reports_that_there_is_no_pairing_to_confirm() {
        let cancelled = crate::rpc::dispatch_json_command(r#"{"op":"cancel_pairing"}"#);
        assert!(cancelled.contains(r#""ok":true"#));

        let confirmed = crate::rpc::dispatch_json_command(r#"{"op":"confirm_pairing"}"#);
        assert!(confirmed.contains("pairing_not_started"));
    }
}
