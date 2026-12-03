//! Actionable I/O diagnostics shared by file, parser and export boundaries.
use std::{error::Error, io};

pub(crate) const MISSING: &str = "[SQLLOG-IO-001] 路径不存在，请核对路径和挂载点";
const ACCESS: &str = "[SQLLOG-IO-002] 访问被拒绝，请检查执行账号、目录权限和文件保护设置";
pub(crate) const EXISTS: &str = "[SQLLOG-IO-003] 目标已存在，请指定新的文件名";
const PATH: &str = "[SQLLOG-IO-004] 路径无效，请检查目录、文件名长度及符号链接";
const SPACE: &str = "[SQLLOG-IO-005] 磁盘空间不足，请检查目标卷剩余空间和文件节点";
const QUOTA: &str = "[SQLLOG-IO-006] 存储配额已用尽，请检查账号或共享目录的配额";
const READ_ONLY: &str = "[SQLLOG-IO-007] 目标只读，请检查挂载状态或选择可写目录";
const SIZE: &str = "[SQLLOG-IO-008] 文件超过大小限制，请分批导出或检查文件大小上限";
const DEVICE: &str = "[SQLLOG-IO-009] 设备读写失败，请检查存储告警并使用健康卷或输入副本";
const BUSY: &str = "[SQLLOG-IO-010] 文件或设备正被占用，请检查占用进程或更换路径";
const HANDLES: &str = "[SQLLOG-IO-011] 打开文件数达到上限，请检查进程和系统的文件句柄";
const NETWORK: &str = "[SQLLOG-IO-012] 连接或挂载失效，请检查共享服务和网络后重新打开文件";
pub(crate) const OTHER: &str = "[SQLLOG-IO-099] I/O 操作失败，请按系统原因检查文件和存储状态";

pub(crate) fn advice(error: &io::Error) -> &'static str {
    use io::ErrorKind as K;
    // Some device and handle errors have no stable, portable ErrorKind.
    #[cfg(unix)]
    match error.raw_os_error() {
        Some(libc::EMFILE | libc::ENFILE) => return HANDLES,
        Some(libc::EIO | libc::ENXIO | libc::ENODEV) => return DEVICE,
        Some(libc::ELOOP) => return PATH,
        _ => {}
    }
    #[cfg(windows)]
    match error.raw_os_error() {
        Some(4) => return HANDLES,
        Some(19) => return READ_ONLY,
        Some(23 | 29 | 30 | 1117) => return DEVICE,
        Some(32 | 33) => return BUSY,
        Some(39 | 112) => return SPACE,
        _ => {}
    }
    match error.kind() {
        K::NotFound => MISSING,
        K::PermissionDenied => ACCESS,
        K::AlreadyExists => EXISTS,
        K::NotADirectory | K::IsADirectory | K::InvalidFilename => PATH,
        K::StorageFull => SPACE,
        K::QuotaExceeded => QUOTA,
        K::ReadOnlyFilesystem => READ_ONLY,
        K::FileTooLarge => SIZE,
        K::ResourceBusy => BUSY,
        K::TimedOut
        | K::StaleNetworkFileHandle
        | K::ConnectionReset
        | K::NetworkUnreachable
        | K::NetworkDown
        | K::HostUnreachable => NETWORK,
        _ => OTHER,
    }
}

pub(crate) fn describe(error: &io::Error) -> String {
    format!("{error} {}", advice(error))
}

/// Arrow/Parquet can wrap an OS error inside a library error.
pub(crate) fn describe_source(error: &(dyn Error + 'static)) -> String {
    let mut source = Some(error);
    while let Some(cause) = source {
        if let Some(io) = cause.downcast_ref::<io::Error>() {
            return format!("{error} {}", advice(io));
        }
        source = cause.source();
    }
    error.to_string()
}

/// Both parser crates flatten their typed I/O variant to a string.
/// Only inspect that variant, never raw SQL or malformed-record diagnostics.
#[cfg(any(
    feature = "sqllog",
    feature = "driver-jdbc",
    feature = "driver-dm-provider"
))]
pub(crate) fn parser_io_advice(reason: &str) -> &'static str {
    reason
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once("(os error "))
        .and_then(|(_, code)| code.parse().ok())
        .map_or(OTHER, |code| advice(&io::Error::from_raw_os_error(code)))
}
