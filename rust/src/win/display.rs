//! モニターの一覧。名前と内蔵画面かどうかは DisplayConfig から取る。

use std::collections::HashMap;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, LPARAM, RECT, WIN32_ERROR};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::core::BOOL;

use crate::log;

/// つながっているモニター 1 台。
#[derive(Debug, Clone)]
pub struct DisplayInfo {
    pub handle: HMONITOR,
    /// 設定に保存する ID。モニターの機器パスで、同じ端子につなぐ限り変わらない。
    pub id: String,
    pub bounds: RECT,
    pub is_primary: bool,
    /// 「ディスプレイ 1 (メイン)」のような、番号と向きの名前。
    pub label: String,
    /// モニターが名乗る機種名。取れなければ空。
    pub friendly_name: String,
    pub is_internal: bool,
}

// SAFETY: HMONITOR はプロセス内のどのスレッドからも使える値
unsafe impl Send for DisplayInfo {}

struct Raw {
    handle: HMONITOR,
    device: String,
    bounds: RECT,
    is_primary: bool,
}

pub fn get_all() -> Vec<DisplayInfo> {
    let targets = target_names();
    let mut raw: Vec<Raw> = Vec::new();

    unsafe extern "system" fn callback(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: data は get_all の raw を指している
        let raw = unsafe { &mut *(data.0 as *mut Vec<Raw>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: MONITORINFOEXW を渡すと cbSize で見分けられる
        if unsafe { GetMonitorInfoW(monitor, &mut info as *mut _ as *mut _) }.as_bool() {
            raw.push(Raw {
                handle: monitor,
                device: from_wide(&info.szDevice),
                bounds: info.monitorInfo.rcMonitor,
                is_primary: info.monitorInfo.dwFlags & 1 != 0,
            });
        }
        true.into()
    }

    // SAFETY: callback は列挙の間だけ raw を使う
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(callback),
            LPARAM(&mut raw as *mut _ as isize),
        );
    }

    let primary = raw
        .iter()
        .find(|m| m.is_primary)
        .map(|m| m.bounds)
        .unwrap_or_default();
    raw.sort_by_key(|m| display_number(&m.device));
    raw.into_iter()
        .map(|m| {
            let target = targets.get(&m.device.to_ascii_uppercase());
            let id = target
                .map(|t| t.path.clone())
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| m.device.clone());
            DisplayInfo {
                handle: m.handle,
                id,
                bounds: m.bounds,
                is_primary: m.is_primary,
                label: make_label(&m.device, m.bounds, m.is_primary, primary),
                friendly_name: target.map(|t| t.friendly_name.clone()).unwrap_or_default(),
                is_internal: target.is_some_and(|t| t.is_internal),
            }
        })
        .collect()
}

struct Target {
    friendly_name: String,
    path: String,
    is_internal: bool,
}

/// GDI の名前（\\.\DISPLAY1、大文字）ごとの、機種名・機器パス・内蔵かどうか。
fn target_names() -> HashMap<String, Target> {
    let mut result = HashMap::new();
    let mut paths: Vec<DISPLAYCONFIG_PATH_INFO>;
    let mut attempt = 0;
    // 表示の切り替え直後は、大きさを聞いてから中身を取るまでに構成が変わって失敗することがあるので、数回やり直す
    loop {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        // SAFETY: 数を受け取るだけ
        if unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
        }
        .is_err()
        {
            return result;
        }
        paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        // SAFETY: 配列の大きさを数で渡している
        let status = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if status == WIN32_ERROR(0) {
            paths.truncate(path_count as usize);
            break;
        }
        if status != ERROR_INSUFFICIENT_BUFFER || attempt >= 4 {
            log::error(&format!("モニターの構成の取得に失敗 (エラー {})", status.0));
            return result;
        }
        attempt += 1;
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    for path in &paths {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        source.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        source.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
        source.header.adapterId = path.sourceInfo.adapterId;
        source.header.id = path.sourceInfo.id;
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        target.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        target.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
        target.header.adapterId = path.targetInfo.adapterId;
        target.header.id = path.targetInfo.id;
        // SAFETY: ヘッダーの size に合った構造体を渡している
        let ok = unsafe {
            DisplayConfigGetDeviceInfo(&mut source.header) == 0
                && DisplayConfigGetDeviceInfo(&mut target.header) == 0
        };
        if !ok {
            continue;
        }
        let tech = target.outputTechnology;
        let is_internal = tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
            || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
            || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
            || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL;
        // 複製表示で 1 つの画面に複数のモニターがあるときは、最初の 1 台を代表にする
        result
            .entry(from_wide(&source.viewGdiDeviceName).to_ascii_uppercase())
            .or_insert(Target {
                friendly_name: from_wide(&target.monitorFriendlyDeviceName),
                path: from_wide(&target.monitorDevicePath),
                is_internal,
            });
    }
    result
}

fn from_wide(buffer: &[u16]) -> String {
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

fn display_number(device: &str) -> u32 {
    let digits: String = device
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect();
    digits
        .chars()
        .rev()
        .collect::<String>()
        .parse()
        .unwrap_or(u32::MAX)
}

/// 「ディスプレイ 1 (上)」のように、番号とメインモニターから見た向きで呼ぶ。
fn make_label(device: &str, bounds: RECT, is_primary: bool, primary: RECT) -> String {
    let number = display_number(device);
    let name = if number == u32::MAX {
        device.to_string()
    } else {
        format!("ディスプレイ {number}")
    };
    if is_primary {
        return format!("{name} (メイン)");
    }
    let dx = (bounds.left + bounds.right - primary.left - primary.right) / 2;
    let dy = (bounds.top + bounds.bottom - primary.top - primary.bottom) / 2;
    let direction = if dy.abs() >= dx.abs() {
        if dy < 0 { "上" } else { "下" }
    } else if dx < 0 {
        "左"
    } else {
        "右"
    };
    format!("{name} ({direction})")
}
