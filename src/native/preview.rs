use super::system;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, mpsc};
use windows::Win32::Foundation::*;
use windows::Win32::Security::{
    Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, w};

pub(super) fn toggle(path: PathBuf) {
    static REQUESTS: OnceLock<mpsc::SyncSender<PathBuf>> = OnceLock::new();
    let sender = REQUESTS.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<PathBuf>(1);
        std::thread::spawn(move || {
            for path in receiver {
                if !super::host::preview(&path) && !seer(&path) {
                    quicklook(&path);
                }
            }
        });
        sender
    });
    let _ = sender.try_send(path);
}

fn seer(path: &Path) -> bool {
    const INVOKE: usize = 5000;
    const IS_VISIBLE: usize = 5004;
    const HIDE: usize = 5005;
    // SAFETY: The class name is NUL-terminated, and an absent Seer window is handled.
    let Ok(owner) = (unsafe { FindWindowW(w!("SeerWindowClass"), PCWSTR::null()) }) else {
        return false;
    };
    let send = |command, payload: &[u16]| {
        let data = COPYDATASTRUCT {
            dwData: command,
            cbData: size_of_val(payload) as u32,
            lpData: if payload.is_empty() {
                std::ptr::null_mut()
            } else {
                payload.as_ptr().cast_mut().cast()
            },
        };
        let mut result = 0;
        // SAFETY: The payload and struct outlive the call. Win32 marshals WM_COPYDATA.
        let delivered = unsafe {
            SendMessageTimeoutW(
                owner,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM((&data as *const COPYDATASTRUCT) as isize),
                SMTO_ABORTIFHUNG,
                350,
                Some(&mut result),
            )
        };
        (delivered.0 != 0).then_some(result)
    };
    match send(IS_VISIBLE, &[]) {
        Some(1) => send(HIDE, &[]).is_some(),
        Some(_) => send(INVOKE, &system::wide(path)).is_some(),
        None => false,
    }
}

fn quicklook(path: &Path) {
    static PIPE: OnceLock<Option<String>> = OnceLock::new();
    let Some(name) = PIPE.get_or_init(|| {
        current_user_sid()
            .ok()
            .map(|sid| format!(r"\\.\pipe\QuickLook.App.Pipe.{sid}"))
    }) else {
        return;
    };
    let path = path.to_string_lossy();
    if path.contains(['\n', '\r', '|']) {
        return;
    }
    if let Ok(mut pipe) = std::fs::OpenOptions::new()
        .write(true)
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(name)
    {
        let _ = writeln!(pipe, "QuickLook.App.PipeMessages.Toggle|{path}");
    }
}

fn current_user_sid() -> windows::core::Result<String> {
    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            // SAFETY: The token is owned and closed at most once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let mut raw = HANDLE::default();
    // SAFETY: GetCurrentProcess returns a process pseudohandle and raw receives an owned token.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw)?;
    }
    let token = Token(raw);
    let mut size = 0;
    // SAFETY: A zero-length query reports the required buffer size without writing any data.
    unsafe {
        let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut size);
    }
    let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
    let mut text = PWSTR::null();
    // SAFETY: The suitably aligned buffer holds the reported bytes. The returned SID lives
    // inside it. ConvertSidToStringSidW allocates a terminated string using LocalAlloc.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut size,
        )?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = String::from_utf16_lossy(text.as_wide());
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid)
    }
}
