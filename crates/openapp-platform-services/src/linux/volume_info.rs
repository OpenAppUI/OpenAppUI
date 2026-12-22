//! Mounted volumes from mountinfo, with bounded probes for network/FUSE mounts.

use crate::{ServiceBackendKind, VolumeInfo, VolumeInfoService};
use openapp_platform::PlatformError;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

static SLOW_PROBES: AtomicUsize = AtomicUsize::new(0);

/// Linux volume-info service: the mounted-volume and statvfs backend behind
/// [`crate::PlatformVolumeInfoService`] on Linux hosts. Snapshots list the mounted volumes with
/// their free and total bytes, the same shape the macOS service publishes.
#[derive(Default)]
pub struct LinuxVolumeInfoService;
impl LinuxVolumeInfoService {
    /// Construct a stateless volume service.
    pub fn new() -> Self {
        Self
    }
}

#[derive(Debug)]
struct Mount {
    path: PathBuf,
    source: PathBuf,
    filesystem: String,
}

fn unescape(value: &str) -> Option<std::ffi::OsString> {
    let mut bytes = Vec::new();
    let mut input = value.bytes();
    while let Some(byte) = input.next() {
        if byte == b'\\' {
            let digits: Vec<_> = input.by_ref().take(3).collect();
            if digits.len() != 3 || !digits.iter().all(|b| (b'0'..=b'7').contains(b)) {
                return None;
            }
            let number = (u16::from(digits[0] - b'0') << 6)
                + (u16::from(digits[1] - b'0') << 3)
                + u16::from(digits[2] - b'0');
            bytes.push(u8::try_from(number).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    Some(std::ffi::OsString::from_vec(bytes))
}

fn parse_mountinfo(input: &str) -> Vec<Mount> {
    input
        .lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let fields: Vec<_> = left.split_whitespace().collect();
            let mut right = right.split_whitespace();
            let filesystem = right.next()?;
            if matches!(
                filesystem,
                "proc"
                    | "sysfs"
                    | "devtmpfs"
                    | "devpts"
                    | "tmpfs"
                    | "cgroup"
                    | "cgroup2"
                    | "securityfs"
                    | "debugfs"
                    | "tracefs"
                    | "pstore"
                    | "mqueue"
                    | "hugetlbfs"
                    | "configfs"
                    | "fusectl"
                    | "autofs"
                    | "bpf"
                    | "binfmt_misc"
                    | "efivarfs"
                    | "nsfs"
                    | "ramfs"
                    | "rpc_pipefs"
                    | "selinuxfs"
                    | "fuse.portal"
                    | "fuse.gvfsd-fuse"
            ) {
                return None;
            }
            let path = PathBuf::from(unescape(fields.get(4)?)?);
            if !path.is_absolute() {
                return None;
            }
            // Every installed snap is a read-only image mounted below /snap, and
            // so is a running AppImage: packages, not volumes. A live system's
            // own root stays.
            if matches!(filesystem, "squashfs" | "fuse.squashfuse" | "fuse.snapfuse")
                && path != std::path::Path::new("/")
            {
                return None;
            }
            Some(Mount {
                path,
                source: PathBuf::from(unescape(right.next()?)?),
                filesystem: filesystem.into(),
            })
        })
        .collect()
}

fn capacity(path: &std::path::Path) -> Option<(u64, u64)> {
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: NUL-terminated path and writable statvfs storage; initialized only on success.
    if unsafe { libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: statvfs returned success and initialized the output.
    let stat = unsafe { stat.assume_init() };
    Some((
        stat.f_blocks.checked_mul(stat.f_frsize)?,
        stat.f_bavail.checked_mul(stat.f_frsize)?,
    ))
}

fn bounded_capacity(mount: &Mount) -> Option<(u64, u64)> {
    if !matches!(
        mount.filesystem.as_str(),
        "nfs" | "nfs4" | "cifs" | "smb3" | "9p"
    ) && !mount.filesystem.starts_with("fuse")
    {
        return capacity(&mount.path);
    }
    // Detached syscalls cannot be killed safely. Cap outstanding slow probes so
    // a permanently stalled server never creates an unbounded thread leak.
    SLOW_PROBES
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < 4).then_some(n + 1)
        })
        .ok()?;
    let path = mount.path.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let result = capacity(&path);
        SLOW_PROBES.fetch_sub(1, Ordering::AcqRel);
        let _ = tx.send(result);
    });
    rx.recv_timeout(Duration::from_millis(100)).ok().flatten()
}

impl crate::service_sealed::Sealed for LinuxVolumeInfoService {}
impl VolumeInfoService for LinuxVolumeInfoService {
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, PlatformError> {
        let input = std::fs::read_to_string("/proc/self/mountinfo").map_err(|e| {
            PlatformError::FileSystem {
                operation: "list_volumes",
                message: e.to_string(),
            }
        })?;
        let labels: Vec<_> = std::fs::read_dir("/dev/disk/by-label")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                Some((
                    std::fs::canonicalize(entry.path()).ok()?,
                    entry.file_name().to_string_lossy().into_owned(),
                ))
            })
            .collect();
        Ok(parse_mountinfo(&input)
            .into_iter()
            .filter_map(|mount| {
                let (total, free) = bounded_capacity(&mount)?;
                let name = labels
                    .iter()
                    .find(|(source, _)| *source == mount.source)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| {
                        mount
                            .path
                            .file_name()
                            .unwrap_or(mount.path.as_os_str())
                            .to_string_lossy()
                            .into_owned()
                    });
                Some(VolumeInfo::new(
                    mount.path,
                    name,
                    total,
                    free.min(total),
                    free.min(total),
                ))
            })
            .collect())
    }
    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::LinuxVolumeInfo
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_mounts_and_pseudo_filesystems() {
        let rows = parse_mountinfo("1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 0:1 / /proc rw - proc proc rw\n3 1 8:2 / /media/My\\040Disk rw shared:1 - ext4 /dev/sdb1 rw\nmalformed");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].path, PathBuf::from("/media/My Disk"));
        assert!(unescape("bad\\999").is_none());
    }
    #[test]
    fn a_desktop_lists_its_disks_and_not_its_packages_or_kernel_mounts() {
        let rows = parse_mountinfo(
            "29 1 259:2 / / rw shared:1 - ext4 /dev/nvme0n1p2 rw\n\
             40 29 259:1 / /boot/efi rw shared:2 - vfat /dev/nvme0n1p1 rw\n\
             50 23 0:40 / /sys/firmware/efi/efivars rw - efivarfs efivarfs rw\n\
             51 23 0:41 / /sys/fs/bpf rw - bpf bpf rw\n\
             52 24 0:42 / /proc/sys/fs/binfmt_misc rw - binfmt_misc binfmt_misc rw\n\
             60 29 7:0 / /snap/core22/1380 ro shared:3 - squashfs /dev/loop0 ro\n\
             61 29 7:1 / /snap/firefox/4336 ro shared:4 - squashfs /dev/loop1 ro\n\
             62 25 0:4 mnt:[4026532] /run/snapd/ns/firefox.mnt rw - nsfs nsfs rw\n\
             70 25 0:60 / /run/user/1000/doc rw - fuse.portal portal rw\n\
             71 25 0:61 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw\n\
             80 29 8:17 / /media/ann/Backup rw shared:5 - exfat /dev/sdb1 rw\n",
        );
        let paths: Vec<_> = rows.iter().map(|row| row.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["/", "/boot/efi", "/media/ann/Backup"]);
    }
    #[test]
    fn live_root_has_capacity() {
        let volumes = LinuxVolumeInfoService::new().list_volumes().unwrap();
        let root = volumes
            .iter()
            .find(|v| v.mount_point == std::path::Path::new("/"))
            .unwrap();
        assert!(root.total_bytes > 0 && root.free_bytes <= root.total_bytes);
    }
}
