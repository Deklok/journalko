//! Windows file helpers: shared-access open and a rename-stable file identity.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

const SHARE_READ_WRITE_DELETE: u32 = 0x7;

/// Opens read-only with full sharing, so the game can still write, rename and delete the file.
pub fn open_shared(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ_WRITE_DELETE)
        .open(path)
}

/// Volume serial number and file index folded into one `u64`. A rename keeps it.
pub fn file_id(file: &File) -> io::Result<u64> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    // SAFETY: the struct is plain data, and the handle stays valid for the whole call.
    let info = unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
        info
    };
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok(index ^ (u64::from(info.dwVolumeSerialNumber) << 32).rotate_left(7))
}
