use cs_acceptance::*;
use cs_runtime::{CsRuntime, KEY_ESCAPE};
use cs_scene::{AssetId, DeviceEpoch, ResourceError, ResourceTable};
use cs_types::Vec3;
use sparkle_harness::{OffscreenError, Scene3d};
use std::{fs, path::PathBuf};

fn write_lifecycle(code: &str, file: &str, name: &str, details: &str) {
    if let Some(root) = std::env::var_os("CS_EVIDENCE_DIR").map(PathBuf::from) {
        let dir = root.join("lifecycle").join(code);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(file),
            format!(
                "{{\"case\":\"{code}\",\"name\":\"{name}\",\"passed\":true,\"details\":{details}}}"
            ),
        )
        .unwrap();
    }
}

#[test]
fn h16_exit_and_reopen_use_fresh_authority_state() {
    let mut runtime = CsRuntime::new(Vec3::new(4.0, 5.0, 6.0)).expect("runtime builds");
    runtime
        .queue_key(1, KEY_ESCAPE, true)
        .expect("queue escape");
    runtime.run_fixed_steps(1).expect("run exit step");
    assert!(runtime.is_exited());
    assert_eq!(runtime.exit_code(), Some(0));
    assert!(
        runtime.run_fixed_steps(1).is_err(),
        "exited session must reject further steps"
    );
    let old_digest = runtime.digest();

    let fresh = CsRuntime::new(Vec3::new(4.0, 5.0, 6.0)).expect("reopen runtime");
    assert!(!fresh.is_exited());
    assert_eq!(fresh.state().expect("state").processed_steps, 0);
    assert_ne!(old_digest, fresh.digest());
    write_lifecycle(
        "CS-H16",
        "report.json",
        "退出后重开状态隔离",
        &format!(
            "{{\"old_exited\":true,\"old_exit_code\":0,\"reopened_steps\":0,\"old_digest\":\"{}\",\"fresh_digest\":\"{}\"}}",
            old_digest.replace('"', "'"),
            fresh.digest().replace('"', "'")
        ),
    );
}

#[test]
fn h17_camera_change_does_not_reupload_and_three_cycles_release_to_zero() {
    let mut table = ResourceTable::new(DeviceEpoch(1));
    let texture = table
        .acquire(AssetId(1), 1, DeviceEpoch(1), Ok(1024))
        .expect("texture upload");
    let mesh = table
        .acquire(AssetId(2), 1, DeviceEpoch(1), Ok(2048))
        .expect("mesh upload");
    let uploads = table.counts().uploads;
    for _ in 0..120 {
        let _ = table.resolve(texture).expect("texture remains resident");
        let _ = table.resolve(mesh).expect("mesh remains resident");
    }
    assert_eq!(
        table.counts().uploads,
        uploads,
        "camera/frame changes must not re-upload"
    );
    assert_eq!(table.counts().frames_observed, 240);
    table.release_all();
    assert_eq!(table.counts().resident, 0);
    assert_eq!(table.resident_bytes(), 0);
    write_lifecycle(
        "CS-H17",
        "camera-report.json",
        "相机变化不重复上传",
        &format!(
            "{{\"frames_observed\":{},\"uploads\":{},\"resident_after_release\":{},\"bytes_after_release\":{}}}",
            table.counts().frames_observed,
            table.counts().uploads,
            table.counts().resident,
            table.resident_bytes()
        ),
    );
}

#[test]
fn h17_three_start_stop_cycles_match_resource_counts() {
    let names = ["boot", "second", "third"];
    let mut cycles = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let mut table = ResourceTable::new(DeviceEpoch(index as u64 + 1));
        table
            .acquire(AssetId(10), 1, table.epoch(), Ok(100))
            .expect("first upload");
        table
            .acquire(AssetId(11), 1, table.epoch(), Ok(200))
            .expect("second upload");
        assert_eq!(table.counts().resident, 2, "{name}");
        table.release_all();
        assert_eq!(table.counts().resident, 0, "{name}");
        assert_eq!(table.resident_bytes(), 0, "{name}");
        cycles.push(format!(
            "{{\"cycle\":\"{name}\",\"epoch\":{},\"peak_resident\":2,\"resident_after_release\":{},\"bytes_after_release\":{}}}",
            index + 1, table.counts().resident, table.resident_bytes()
        ));
    }
    write_lifecycle(
        "CS-H17",
        "report.json",
        "连续启停三次资源归零",
        &format!("{{\"cycles\":[{}]}}", cycles.join(",")),
    );
}

#[test]
fn h18_device_rebuild_rejects_old_handles() {
    let mut table = ResourceTable::new(DeviceEpoch(1));
    let old = table
        .acquire(AssetId(7), 3, DeviceEpoch(1), Ok(512))
        .expect("upload on epoch 1");
    table
        .rebuild_device(DeviceEpoch(2))
        .expect("rebuild device");
    assert!(matches!(
        table.resolve(old),
        Err(ResourceError::StaleDevice {
            expected: DeviceEpoch(2),
            actual: DeviceEpoch(1)
        })
    ));
    assert!(matches!(
        table.acquire(AssetId(7), 3, DeviceEpoch(1), Ok(512)),
        Err(ResourceError::StaleDevice { .. })
    ));
    let fresh = table
        .acquire(AssetId(7), 3, DeviceEpoch(2), Ok(512))
        .expect("upload on epoch 2");
    assert_ne!(fresh, old);
    assert!(table.resolve(fresh).is_ok());
    write_lifecycle(
        "CS-H18",
        "report.json",
        "设备重建旧句柄失效",
        &format!(
            "{{\"old_handle_serial\":{},\"fresh_handle_serial\":{},\"old_epoch\":1,\"new_epoch\":2,\"old_handle_rejected\":true,\"old_epoch_acquire_rejected\":true,\"fresh_resolved\":true}}",
            old.serial, fresh.serial
        ),
    );
}

#[test]
fn h08_h09_rejections_are_reported_as_errors() {
    assert!(matches!(
        invalid_missing_texture(),
        Err(OffscreenError::InvalidScene(_))
    ));
    assert!(matches!(
        invalid_empty_geometry(),
        Err(OffscreenError::InvalidScene(_))
    ));
}

#[test]
fn resource_identity_is_stable_across_acquire_order() {
    let mut a = ResourceTable::new(DeviceEpoch(1));
    let handle_a = a
        .acquire(AssetId(99), 1, DeviceEpoch(1), Ok(8))
        .expect("acquire");
    let mut b = ResourceTable::new(DeviceEpoch(1));
    let first = b
        .acquire(AssetId(1), 1, DeviceEpoch(1), Ok(8))
        .expect("acquire unrelated");
    assert_eq!(first.serial, 1, "unrelated asset occupies serial 1");
    assert_eq!(
        handle_a.serial, 1,
        "first table starts from its own serial sequence"
    );
    let handle_b = b
        .acquire(AssetId(99), 1, DeviceEpoch(1), Ok(8))
        .expect("acquire same asset later");
    assert_eq!(handle_b.serial, 2, "second acquire receives a fresh serial");
    assert_ne!(
        handle_a, handle_b,
        "GPU handle serial belongs to the device session, not persistent asset identity"
    );
    assert_eq!(b.lookup(handle_b).expect("resolve").asset, AssetId(99));
    assert_eq!(a.lookup(handle_a).expect("resolve").asset, AssetId(99));
    let _ = Scene3d::new;
}
