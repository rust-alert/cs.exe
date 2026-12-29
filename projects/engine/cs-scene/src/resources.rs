//! 资源身份与设备生命周期。
//!
//! 资产定义身份（`AssetId`）、内容修订、设备 epoch 与 GPU 句柄彼此分离：句柄只在创建它的
//! 设备 epoch 内有效；相机变化不触发重新上传；场景重载或设备重建后旧句柄被明确拒绝。

use std::collections::BTreeMap;

use crate::AssetId;

/// GPU 设备代次。设备重建后 epoch 必须递增。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceEpoch(pub u64);

/// 已上传资源的 GPU 句柄；序号与代次共同构成身份，不依赖数组下标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GpuHandle {
    pub epoch: DeviceEpoch,
    pub serial: u64,
    pub generation: u32,
}

/// 资源生命周期错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceError {
    MissingAsset(AssetId),
    InvalidRevision {
        asset: AssetId,
        revision: u64,
    },
    StaleDevice {
        expected: DeviceEpoch,
        actual: DeviceEpoch,
    },
    UnknownHandle(GpuHandle),
    UploadFailed {
        asset: AssetId,
        message: String,
    },
}

impl std::fmt::Display for ResourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingAsset(asset) => {
                write!(f, "resource {:016x} is not declared in this scene", asset.0)
            }
            Self::InvalidRevision { asset, revision } => {
                write!(
                    f,
                    "resource {:016x} has invalid revision {revision}",
                    asset.0
                )
            }
            Self::StaleDevice { expected, actual } => {
                write!(
                    f,
                    "device epoch mismatch: table is {:?}, caller is {:?}",
                    expected, actual
                )
            }
            Self::UnknownHandle(handle) => write!(f, "gpu handle {:?} is unknown or stale", handle),
            Self::UploadFailed { asset, message } => {
                write!(f, "upload failed for resource {:016x}: {message}", asset.0)
            }
        }
    }
}

impl std::error::Error for ResourceError {}

/// 已上传条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResidentResource {
    pub asset: AssetId,
    pub revision: u64,
    pub handle: GpuHandle,
    pub bytes: u64,
}

/// 资源表观测面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResourceCounts {
    pub resident: usize,
    pub uploads: u64,
    pub reuses: u64,
    pub released: u64,
    pub device_rebuilds: u64,
    pub frames_observed: u64,
}

/// 设备资源表。只管理身份与生命周期，不直接调用 GPU。
#[derive(Debug, Clone)]
pub struct ResourceTable {
    epoch: DeviceEpoch,
    next_serial: u64,
    entries: BTreeMap<AssetId, ResidentResource>,
    bytes: u64,
    uploads: u64,
    reuses: u64,
    released: u64,
    device_rebuilds: u64,
    frames: u64,
}

impl ResourceTable {
    pub fn new(epoch: DeviceEpoch) -> Self {
        Self {
            epoch,
            next_serial: 1,
            entries: BTreeMap::new(),
            bytes: 0,
            uploads: 0,
            reuses: 0,
            released: 0,
            device_rebuilds: 0,
            frames: 0,
        }
    }

    pub fn epoch(&self) -> DeviceEpoch {
        self.epoch
    }

    pub fn counts(&self) -> ResourceCounts {
        ResourceCounts {
            resident: self.entries.len(),
            uploads: self.uploads,
            reuses: self.reuses,
            released: self.released,
            device_rebuilds: self.device_rebuilds,
            frames_observed: self.frames,
        }
    }

    pub fn resident_bytes(&self) -> u64 {
        self.bytes
    }

    /// 首次上传或内容修订变化时创建新句柄。相同资产与修订在相机变化后重复调用不会重新上传。
    pub fn acquire(
        &mut self,
        asset: AssetId,
        revision: u64,
        epoch: DeviceEpoch,
        payload: Result<u64, String>,
    ) -> Result<GpuHandle, ResourceError> {
        if epoch != self.epoch {
            return Err(ResourceError::StaleDevice {
                expected: self.epoch,
                actual: epoch,
            });
        }
        if revision == 0 {
            return Err(ResourceError::InvalidRevision { asset, revision });
        }
        if let Some(entry) = self.entries.get(&asset) {
            if entry.revision == revision {
                self.reuses += 1;
                return Ok(entry.handle);
            }
        }
        let bytes = payload.map_err(|message| ResourceError::UploadFailed { asset, message })?;
        let generation = self
            .entries
            .get(&asset)
            .map(|e| e.handle.generation.wrapping_add(1))
            .unwrap_or(1);
        let handle = GpuHandle {
            epoch: self.epoch,
            serial: self.next_serial,
            generation,
        };
        self.next_serial += 1;
        if let Some(previous) = self.entries.insert(
            asset,
            ResidentResource {
                asset,
                revision,
                handle,
                bytes,
            },
        ) {
            self.bytes = self.bytes.saturating_sub(previous.bytes);
            self.released += 1;
        }
        self.bytes = self.bytes.saturating_add(bytes);
        self.uploads += 1;
        Ok(handle)
    }

    /// 在表内按句柄解析资源；旧设备或旧代次句柄一律失效。
    pub fn resolve(&mut self, handle: GpuHandle) -> Result<&ResidentResource, ResourceError> {
        if handle.epoch != self.epoch {
            return Err(ResourceError::StaleDevice {
                expected: self.epoch,
                actual: handle.epoch,
            });
        }
        self.frames += 1;
        self.entries
            .values()
            .find(|entry| entry.handle == handle)
            .ok_or(ResourceError::UnknownHandle(handle))
    }

    pub fn lookup(&self, handle: GpuHandle) -> Result<&ResidentResource, ResourceError> {
        if handle.epoch != self.epoch {
            return Err(ResourceError::StaleDevice {
                expected: self.epoch,
                actual: handle.epoch,
            });
        }
        self.entries
            .values()
            .find(|entry| entry.handle == handle)
            .ok_or(ResourceError::UnknownHandle(handle))
    }

    /// 设备重建：丢弃全部旧句柄与缓存，epoch 必须变化。
    pub fn rebuild_device(&mut self, new_epoch: DeviceEpoch) -> Result<(), ResourceError> {
        if new_epoch == self.epoch {
            return Err(ResourceError::StaleDevice {
                expected: self.epoch,
                actual: new_epoch,
            });
        }
        self.released += self.entries.len() as u64;
        self.entries.clear();
        self.bytes = 0;
        self.epoch = new_epoch;
        self.device_rebuilds += 1;
        Ok(())
    }

    /// 释放全部驻留资源；计数归零。
    pub fn release_all(&mut self) {
        self.released += self.entries.len() as u64;
        self.entries.clear();
        self.bytes = 0;
    }

    /// 场景重载使用全新的表，不复用旧缓存。
    pub fn for_reloaded_scene(&self) -> Self {
        Self::new(DeviceEpoch(self.epoch.0.saturating_add(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_change_reuses_resources_without_reupload() {
        let mut table = ResourceTable::new(DeviceEpoch(1));
        let handle = table
            .acquire(AssetId(7), 1, DeviceEpoch(1), Ok(512))
            .unwrap();
        let before = table.counts();
        assert_eq!(table.resolve(handle).unwrap().bytes, 512);
        let again = table
            .acquire(AssetId(7), 1, DeviceEpoch(1), Ok(512))
            .unwrap();
        assert_eq!(again, handle);
        assert_eq!(table.counts().uploads, before.uploads);
        assert_eq!(table.counts().reuses, 1);
    }

    #[test]
    fn device_rebuild_invalidates_old_handles_and_requires_new_epoch() {
        let mut table = ResourceTable::new(DeviceEpoch(1));
        let old = table
            .acquire(AssetId(7), 1, DeviceEpoch(1), Ok(512))
            .unwrap();
        assert!(matches!(
            table.rebuild_device(DeviceEpoch(1)),
            Err(ResourceError::StaleDevice { .. })
        ));
        table.rebuild_device(DeviceEpoch(2)).unwrap();
        assert!(matches!(
            table.resolve(old),
            Err(ResourceError::StaleDevice { .. })
        ));
        assert_eq!(table.counts().resident, 0);
        let fresh = table
            .acquire(AssetId(7), 1, DeviceEpoch(2), Ok(512))
            .unwrap();
        assert_ne!(fresh.epoch, old.epoch);
    }

    #[test]
    fn upload_failures_are_structured_and_leave_table_unchanged() {
        let mut table = ResourceTable::new(DeviceEpoch(1));
        let err = table
            .acquire(
                AssetId(1),
                1,
                DeviceEpoch(1),
                Err("device removed".to_string()),
            )
            .unwrap_err();
        assert!(matches!(err, ResourceError::UploadFailed { .. }));
        assert_eq!(table.counts().resident, 0);
        assert!(matches!(
            table.acquire(AssetId(1), 0, DeviceEpoch(1), Ok(1)),
            Err(ResourceError::InvalidRevision { .. })
        ));
    }

    #[test]
    fn reload_uses_fresh_identity_and_three_cycles_release_to_zero() {
        for cycle in 0..3 {
            let mut table = ResourceTable::new(DeviceEpoch(cycle + 1));
            table.acquire(AssetId(1), 1, table.epoch(), Ok(10)).unwrap();
            table.acquire(AssetId(2), 1, table.epoch(), Ok(20)).unwrap();
            assert_eq!(table.counts().resident, 2);
            table.release_all();
            assert_eq!(table.counts().resident, 0);
            assert_eq!(table.resident_bytes(), 0);
            let reloaded = table.for_reloaded_scene();
            assert_ne!(reloaded.epoch(), table.epoch());
            assert_eq!(reloaded.counts().resident, 0);
        }
    }
}
