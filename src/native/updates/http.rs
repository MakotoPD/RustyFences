use crate::native::system;
use std::ffi::c_void;
use std::io::{self, Read};
use std::ptr::{NonNull, null, null_mut};
use std::time::{Duration, Instant};
use windows::Win32::Networking::WinHttp::*;
use windows::core::{PCWSTR, w};

struct Handle(NonNull<c_void>);

impl Handle {
    fn new(raw: *mut c_void) -> io::Result<Self> {
        NonNull::new(raw)
            .map(Self)
            .ok_or_else(io::Error::last_os_error)
    }

    fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Each handle is owned here and is closed once, before its parent.
        unsafe {
            let _ = WinHttpCloseHandle(self.raw());
        }
    }
}

struct Body<'a> {
    request: &'a Handle,
    deadline: Instant,
}

impl Read for Body<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if Instant::now() >= self.deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let length = buffer.len().min(u32::MAX as usize) as u32;
        let mut read = 0;
        // SAFETY: The request is synchronous and the output buffer holds at least length bytes.
        unsafe {
            WinHttpReadData(
                self.request.raw(),
                buffer.as_mut_ptr().cast(),
                length,
                &mut read,
            )
        }
        .map_err(io::Error::other)?;
        Ok(read as usize)
    }
}

pub(super) fn get<T>(
    host: PCWSTR,
    path: &str,
    headers: &str,
    consume: impl FnOnce(u32, &mut dyn Read) -> io::Result<T>,
) -> io::Result<T> {
    let path = system::wide(path);
    let headers: Vec<_> = headers.encode_utf16().collect();
    // SAFETY: host comes from a static wide string, and path and headers live through the
    // synchronous calls. Session, connection and request handles close in reverse order.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("RustyFences updater"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.raw(), 6_000, 6_000, 7_000, 12_000).map_err(io::Error::other)?;
        let connection = Handle::new(WinHttpConnect(session.raw(), host, 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.raw(),
            w!("GET"),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSetOption(
            Some(request.raw()),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP.to_ne_bytes()),
        )
        .map_err(io::Error::other)?;
        WinHttpSetOption(
            Some(request.raw()),
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            Some(&WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH.to_ne_bytes()),
        )
        .map_err(io::Error::other)?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        WinHttpSendRequest(request.raw(), Some(&headers), None, 0, 0, 0)
            .map_err(io::Error::other)?;
        WinHttpReceiveResponse(request.raw(), null_mut()).map_err(io::Error::other)?;
        // WINHTTP_QUERY_FLAG_NUMBER writes a DWORD into the supplied buffer.
        WinHttpQueryHeaders(
            request.raw(),
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut size,
            null_mut(),
        )
        .map_err(io::Error::other)?;
        consume(
            status,
            &mut Body {
                request: &request,
                deadline: Instant::now() + Duration::from_secs(180),
            },
        )
    }
}
