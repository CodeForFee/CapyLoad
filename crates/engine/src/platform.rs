//! The few Windows calls the engine needs.
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::*;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::SystemInformation::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
};

/// Sparse files let far offsets be written without NTFS zero-filling everything before them.
/// Best effort: FAT/exFAT have no sparse support and simply stay dense.
pub fn set_sparse(f: &File, on: bool) {
    let input = FILE_SET_SPARSE_BUFFER { SetSparse: on as _ };
    let mut n = 0;
    unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            FSCTL_SET_SPARSE,
            &input as *const _ as _,
            size_of_val(&input) as u32,
            null_mut(),
            0,
            &mut n,
            null_mut(),
        );
    }
}

/// True for spinning disks. Unknown devices (network, virtual) count as fast.
pub fn is_hdd(dir: &Path) -> bool {
    let Ok(abs) = std::path::absolute(dir) else { return false };
    let Some(Component::Prefix(p)) = abs.components().next() else { return false };
    let letter = match p.kind() {
        Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d as char,
        _ => return false,
    };
    let name: Vec<u16> = format!(r"\\.\{letter}:").encode_utf16().chain([0]).collect();
    unsafe {
        // Access 0 = query only, works without admin rights.
        let h = CreateFileW(name.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        let q = STORAGE_PROPERTY_QUERY {
            PropertyId: StorageDeviceSeekPenaltyProperty,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut d: DEVICE_SEEK_PENALTY_DESCRIPTOR = std::mem::zeroed();
        let mut n = 0;
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            &q as *const _ as _,
            size_of_val(&q) as u32,
            &mut d as *mut _ as _,
            size_of_val(&d) as u32,
            &mut n,
            null_mut(),
        );
        CloseHandle(h);
        ok != 0 && std::ptr::addr_of!(d.IncursSeekPenalty).cast::<u8>().read() != 0
    }
}

/// Write-buffer budget for this machine: 5% of free RAM, 16..=256 MB.
pub fn buffer_budget() -> usize {
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let free = if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 { m.ullAvailPhys } else { 1 << 30 };
    (free / 20).clamp(16 << 20, 256 << 20) as usize
}

/// Move a file or folder to the Recycle Bin.
pub fn recycle(path: &Path) -> io::Result<()> {
    // Double NUL: the API takes a list.
    let from: Vec<u16> = std::path::absolute(path)?.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING) as u16;
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 && op.fAnyOperationsAborted == 0 { Ok(()) } else { Err(io::Error::other("could not move to the Recycle Bin")) }
}

/// Minutes since local midnight.
pub fn minute_of_day() -> u32 {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    t.wHour as u32 * 60 + t.wMinute as u32
}

pub fn free_space(dir: &Path) -> Option<u64> {
    let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    (unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, null_mut(), null_mut()) } != 0).then_some(free)
}

/// DPAPI: only this Windows user on this machine can read it back.
pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, true)
}

pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    dpapi(data, false)
}

fn dpapi(data: &[u8], seal: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    unsafe {
        let ok = if seal {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(v)
    }
}

/// While alive: no EcoQoS throttling of this process and no idle sleep.
pub struct KeepAwake(HANDLE);
unsafe impl Send for KeepAwake {}
unsafe impl Sync for KeepAwake {}

impl KeepAwake {
    pub fn new() -> Self {
        let mut why: Vec<u16> = "Downloading".encode_utf16().chain([0]).collect();
        unsafe {
            let mut ctx: REASON_CONTEXT = std::mem::zeroed();
            ctx.Flags = POWER_REQUEST_CONTEXT_SIMPLE_STRING;
            ctx.Reason.SimpleReasonString = why.as_mut_ptr();
            let h = PowerCreateRequest(&ctx);
            if h != INVALID_HANDLE_VALUE {
                PowerSetRequest(h, PowerRequestSystemRequired);
            }
            // ponytail: never handed back to "let Windows decide"; an idle process uses no CPU to throttle.
            let t = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: 0,
            };
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                &t as *const _ as _,
                size_of_val(&t) as u32,
            );
            KeepAwake(h)
        }
    }
}

impl Default for KeepAwake {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE {
            // Closing the handle also drops the request.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Mark-of-the-Web, so SmartScreen and Defender treat the file like any browser download.
/// Only the origin is stored: full URLs often carry session tokens.
pub fn mark_of_the_web(file: &Path, url: &str) -> io::Result<()> {
    let origin = url::Url::parse(url).ok().map(|u| u.origin().ascii_serialization()).filter(|o| o != "null");
    let mut s = String::from("[ZoneTransfer]\r\nZoneId=3\r\n");
    if let Some(o) = origin {
        s += &format!("HostUrl={o}\r\n");
    }
    let mut ads = file.as_os_str().to_owned();
    ads.push(":Zone.Identifier");
    std::fs::write(ads, s)
}

#[cfg(test)]
mod tests {
    #[test]
    fn machine_queries_do_not_fail() {
        let dir = std::env::temp_dir();
        super::is_hdd(&dir);
        assert!(super::buffer_budget() >= 16 << 20);
        assert!(super::free_space(&dir).unwrap() > 0);
        drop(super::KeepAwake::new());
        let sealed = super::protect(b"cookie").unwrap();
        assert_ne!(sealed, b"cookie");
        assert_eq!(super::unprotect(&sealed).unwrap(), b"cookie");
        let f = dir.join(format!("capy-motw-{}.txt", std::process::id()));
        std::fs::write(&f, "x").unwrap();
        super::mark_of_the_web(&f, "https://h.example/p?token=secret").unwrap();
        let mut ads = f.clone().into_os_string();
        ads.push(":Zone.Identifier");
        let got = std::fs::read_to_string(ads).unwrap();
        assert!(got.contains("ZoneId=3") && got.contains("https://h.example") && !got.contains("secret"));
        std::fs::remove_file(f).unwrap();
    }
}
