//! 新しいバージョンの確認。

use std::ffi::c_void;
use std::ptr::null_mut;

use serde_json::Value;
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest,
};
use windows::core::{Error, PCWSTR, Result, w};

use super::{guard, host, window};
use crate::app::View;
use crate::core::version::Version;
use crate::state::Release;

const HOST: PCWSTR = w!("api.github.com");
const PATH: PCWSTR = w!("/repos/mimaraka/aviutl2-plugin-curve_editor/releases/latest");
/// GitHubのAPIは、名前を名乗らない接続を拒否する。
const USER_AGENT: PCWSTR = w!("CurveEditor");
const STATUS_OK: u32 = 200;
/// 想定外に大きな応答を読み込み続けないための上限。
const MAX_RESPONSE_SIZE: usize = 4 << 20;

/// 別のスレッドで確認し、新しいバージョンがあればWebUIに知らせる。
pub fn check() {
    let spawned = std::thread::Builder::new()
        .name("curve_editor update".to_owned())
        .spawn(|| {
            guard(|| {
                if let Some(release) = find_update() {
                    host().state.write(|state| state.update = Some(release));
                    window::run_on_ui(|| {
                        window::post(View::Main, "NotifyUpdateAvailable", Value::Null);
                    });
                }
            })
        });
    if let Err(error) = spawned {
        log::error!("failed to check for updates: {error}");
    }
}

fn find_update() -> Option<Release> {
    let response = fetch()
        .inspect_err(|error| log::info!("failed to check for updates: {error}"))
        .ok()??;
    let data: Value = serde_json::from_slice(&response).ok()?;
    let release = Release {
        version: Version::parse(data.get("tag_name")?.as_str()?)?,
        notes: data.get("body")?.as_str()?.to_owned(),
    };
    release
        .version
        .is_newer_than(&Version::current())
        .then_some(release)
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// 最新のリリースの情報を取得する。まだ公開されていないなどで得られなければ`None`になる。
fn fetch() -> Result<Option<Vec<u8>>> {
    let access = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
    unsafe {
        let session = Handle::new(WinHttpOpen(USER_AGENT, access, None, None, 0))?;
        let connection = WinHttpConnect(session.0, HOST, INTERNET_DEFAULT_HTTPS_PORT, 0);
        let connection = Handle::new(connection)?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            PATH,
            None,
            None,
            null_mut(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, null_mut())?;

        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&raw mut status).cast()),
            &mut size,
            null_mut(),
        )?;
        if status != STATUS_OK {
            log::info!("no release was found (status {status})");
            return Ok(None);
        }

        let mut response = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let mut length = 0;
            let capacity = buffer.len() as u32;
            WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), capacity, &mut length)?;
            if length == 0 {
                return Ok(Some(response));
            }
            response.extend_from_slice(&buffer[..length as usize]);
            if response.len() > MAX_RESPONSE_SIZE {
                return Ok(None);
            }
        }
    }
}
