//! Read-only virtual-desktop discovery adapted from PecoFence (Apache-2.0),
//! crates/platform/src/wallpaper.rs. Explorer owns these keys.

use super::system::wide;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::core::PCWSTR;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Desktops {
    pub current: Option<[u8; 16]>,
    pub listed: Vec<[u8; 16]>,
}

impl Desktops {
    pub fn allows(&self, desired: Option<[u8; 16]>) -> bool {
        desired.is_none_or(|id| {
            self.current.is_none_or(|current| current == id)
                || !self.listed.is_empty() && !self.listed.contains(&id)
        })
    }

    pub fn read() -> Self {
        let listed = read(KEY, "VirtualDesktopIDs")
            .map(|bytes| bytes.as_chunks::<16>().0.to_vec())
            .unwrap_or_default();
        let current = desktop(KEY).or_else(|| {
            let mut session = 0;
            // SAFETY: The process ID is our own and the session out parameter is writable.
            unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session).ok()?; }
            desktop(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\VirtualDesktops"))
        }).or_else(|| (listed.len() == 1).then(|| listed[0]));
        Self { current, listed }
    }
}

fn desktop(key: &str) -> Option<[u8; 16]> {
    read(key, "CurrentVirtualDesktop")?
        .as_slice()
        .try_into()
        .ok()
}

fn read(key: &str, name: &str) -> Option<Vec<u8>> {
    let key = wide(key);
    let name = wide(name);
    let (key, name) = (PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
    // SAFETY: Both strings are terminated and live. RegGetValueW first reports the
    // length, then copies at most that many bytes into the provided buffer.
    unsafe {
        let mut size = 0;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_BINARY,
            None,
            None,
            Some(&mut size),
        )
        .is_err()
            || size == 0
            || size > 65536
        {
            return None;
        }
        let mut data = vec![0; size as usize];
        if RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_BINARY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .is_err()
        {
            return None;
        }
        data.truncate(size as usize);
        Some(data)
    }
}
