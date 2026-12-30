//! Windows virtual display adapters (Issue #57).

pub mod topology;
pub mod vdd_backends;
pub mod vdd_xml;
pub mod watchdog;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::time::{SystemTime, UNIX_EPOCH};

    use wireless_display_app::ports::{TopologySnapshotRepository, VirtualDisplayBackend};
    use wireless_display_domain::mode::VirtualDisplayMode;
    use wireless_display_domain::topology::DisplayTopologySnapshot;

    use crate::topology::{JsonTopologySnapshotRepository, WindowsDisplayTopologyManager};
    use crate::vdd_backends::{
        PARSEC_VDD_BACKEND_ID, ParsecVddBackend, VIRTUAL_DRIVERS_BACKEND_ID,
        VirtualDriversVddBackend, plan_driver_install,
    };
    use crate::vdd_xml::{
        RELOAD_DRIVER_COMMAND, VddCommandKind, VddCommandRequest, read_monitor_count,
        update_monitor_count_and_mode,
    };
    use crate::watchdog::{WatchdogCommandOptions, execute_recovery_if_orphaned};

    #[test]
    fn vdd_xml_updates_monitor_count_and_deduplicates_resolutions() {
        let mode = VirtualDisplayMode {
            width: 2560,
            height: 1440,
            refresh_rate_hz: 120,
        };
        let xml1 = update_monitor_count_and_mode(None, 1, mode);
        assert_eq!(read_monitor_count(&xml1), 1);

        let xml2 = update_monitor_count_and_mode(Some(&xml1), 2, mode);
        assert_eq!(read_monitor_count(&xml2), 2);
        assert_eq!(xml2.matches("<resolution>").count(), 1);

        assert_eq!(
            VddCommandRequest {
                kind: VddCommandKind::ReloadDriver,
                count: 0,
            }
            .format_wire_command(),
            RELOAD_DRIVER_COMMAND
        );
        assert_eq!(
            VddCommandRequest {
                kind: VddCommandKind::SetDisplayCount,
                count: -5,
            }
            .format_wire_command(),
            "SETDISPLAYCOUNT 0"
        );
    }

    #[test]
    fn watchdog_recovers_orphaned_monitor_and_restores_topology() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let snap_path = std::env::temp_dir().join(format!("lss_wd_snap_{nanos}.json"));

        let vdd = VirtualDriversVddBackend::new(true);
        let parsec = ParsecVddBackend::new(true);
        let mon = vdd
            .create_virtual_monitor(VirtualDisplayMode::default())
            .unwrap();
        assert!(vdd.send_heartbeat(&mon.monitor_id));

        let repo = JsonTopologySnapshotRepository::new(snap_path.clone());
        let snapshot = DisplayTopologySnapshot {
            backend_id: Some(VIRTUAL_DRIVERS_BACKEND_ID.to_owned()),
            virtual_monitor_id: Some(mon.monitor_id.clone()),
            ..DisplayTopologySnapshot::default()
        };
        repo.save(&snapshot).unwrap();

        let opts = WatchdogCommandOptions::try_parse_args(&[
            "--parent-pid",
            "9999",
            "--snapshot",
            snap_path.to_str().unwrap(),
            "--monitor-id",
            &mon.monitor_id,
            "--backend",
            VIRTUAL_DRIVERS_BACKEND_ID,
        ])
        .unwrap();

        let topology = WindowsDisplayTopologyManager::default();
        let backends: [&dyn VirtualDisplayBackend; 2] = [&vdd, &parsec];
        assert!(execute_recovery_if_orphaned(&opts, &backends, &topology));
        assert_eq!(topology.restore_count(), 1);
        assert!(!vdd.send_heartbeat(&mon.monitor_id));
        assert!(!snap_path.exists());

        let plan = plan_driver_install(PARSEC_VDD_BACKEND_ID, r"C:\drivers\parsecvdd.inf");
        assert!(plan.requires_elevation);
    }
}
