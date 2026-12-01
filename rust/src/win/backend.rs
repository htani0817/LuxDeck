//! 1 台のモニターの明るさを読み書きする方法（DDC/CI と WMI）。どれも時間がかかるので UI スレッドから呼ばない。

use std::sync::Mutex;

use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitor, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, PHYSICAL_MONITOR,
    SetVCPFeature,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE, WbemLocator,
};
use windows::core::{BSTR, w};

use crate::core::brightness::{clamp, from_percent, to_percent};

const VCP_BRIGHTNESS: u8 = 0x10;
const VCP_CONTRAST: u8 = 0x12;

pub enum Backend {
    Ddc(DdcBackend),
    Wmi(WmiBackend),
}

impl Backend {
    /// 画面に出す方式名。
    pub fn kind(&self) -> &'static str {
        match self {
            Backend::Ddc(_) => "DDC/CI",
            Backend::Wmi(_) => "内蔵ディスプレイ",
        }
    }

    pub fn read_brightness(&self) -> Option<i32> {
        match self {
            Backend::Ddc(d) => d.read(VCP_BRIGHTNESS),
            Backend::Wmi(w) => w.read(),
        }
    }

    pub fn read_contrast(&self) -> Option<i32> {
        match self {
            Backend::Ddc(d) => d.read(VCP_CONTRAST),
            Backend::Wmi(_) => None,
        }
    }

    pub fn write_brightness(&self, percent: i32) {
        match self {
            Backend::Ddc(d) => d.write(VCP_BRIGHTNESS, percent),
            Backend::Wmi(w) => w.write(percent),
        }
    }

    pub fn write_contrast(&self, percent: i32) {
        if let Backend::Ddc(d) = self {
            d.write(VCP_CONTRAST, percent);
        }
    }

    /// 内蔵画面は WMI、外付けは DDC/CI。内蔵でも WMI が使えなければ DDC/CI を試す。
    /// 戻り値は (方式, 明るさ, コントラスト)。
    pub fn probe(monitor: HMONITOR, is_internal: bool) -> Option<(Backend, i32, Option<i32>)> {
        if is_internal {
            let wmi = WmiBackend;
            if let Some(b) = wmi.read() {
                return Some((Backend::Wmi(wmi), b, None));
            }
        }
        let ddc = DdcBackend::open(monitor)?;
        let brightness = ddc.read(VCP_BRIGHTNESS)?;
        let contrast = ddc.read(VCP_CONTRAST);
        Some((Backend::Ddc(ddc), brightness, contrast))
    }
}

/// 外付けモニター。PC からモニターの設定を操作する DDC/CI（MCCS の VCP コード）で読み書きする。
pub struct DdcBackend {
    inner: Mutex<DdcInner>,
}

struct DdcInner {
    monitors: Vec<HANDLE>,
    max_brightness: u32,
    max_contrast: u32,
    closed: bool,
}

// SAFETY: 物理モニターのハンドルはどのスレッドからでも使え、使うときは Mutex で 1 つずつにしている
unsafe impl Send for DdcBackend {}
unsafe impl Sync for DdcBackend {}

impl DdcBackend {
    fn open(monitor: HMONITOR) -> Option<DdcBackend> {
        let mut count = 0u32;
        // SAFETY: 数を受け取るだけ
        unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) }.ok()?;
        if count == 0 {
            return None;
        }
        let mut physical = vec![PHYSICAL_MONITOR::default(); count as usize];
        // SAFETY: 配列の大きさは count
        unsafe { GetPhysicalMonitorsFromHMONITOR(monitor, &mut physical) }.ok()?;
        Some(DdcBackend {
            inner: Mutex::new(DdcInner {
                monitors: physical.iter().map(|p| p.hPhysicalMonitor).collect(),
                max_brightness: 100,
                max_contrast: 100,
                closed: false,
            }),
        })
    }

    fn read(&self, code: u8) -> Option<i32> {
        let mut inner = self.inner.lock().ok()?;
        if inner.closed {
            return None;
        }
        // DDC/CI はたまに答えを取りこぼすので、少し待って数回試す
        for _ in 0..3 {
            let mut current = 0u32;
            let mut maximum = 0u32;
            // SAFETY: 受け取り先は手元の変数
            let ok = unsafe {
                GetVCPFeatureAndVCPFeatureReply(
                    inner.monitors[0],
                    code,
                    None,
                    &mut current,
                    Some(&mut maximum),
                )
            } != 0;
            if ok && maximum > 0 {
                if code == VCP_BRIGHTNESS {
                    inner.max_brightness = maximum;
                } else {
                    inner.max_contrast = maximum;
                }
                return Some(to_percent(current, maximum));
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        None
    }

    fn write(&self, code: u8, percent: i32) {
        let Ok(inner) = self.inner.lock() else { return };
        if inner.closed {
            return;
        }
        let maximum = if code == VCP_BRIGHTNESS {
            inner.max_brightness
        } else {
            inner.max_contrast
        };
        let value = from_percent(percent, maximum);
        // 複製表示で 1 つの画面に複数台あるときは、全部に同じ値を送る
        for &handle in &inner.monitors {
            // SAFETY: 開いている物理モニターのハンドル
            if unsafe { SetVCPFeature(handle, code, value) } == 0 {
                // 取りこぼしたときに 1 回だけ送り直す
                std::thread::sleep(std::time::Duration::from_millis(40));
                unsafe { SetVCPFeature(handle, code, value) };
            }
        }
    }

    fn close(&self) {
        if let Ok(mut inner) = self.inner.lock()
            && !inner.closed
        {
            inner.closed = true;
            for &handle in &inner.monitors {
                // SAFETY: GetPhysicalMonitorsFromHMONITOR で開いたハンドルを 1 回だけ閉じる
                let _ = unsafe { DestroyPhysicalMonitor(handle) };
            }
        }
    }
}

impl Drop for DdcBackend {
    fn drop(&mut self) {
        self.close();
    }
}

/// ノート PC などの内蔵画面。Windows の WMI（WmiMonitorBrightness）で読み書きする。
pub struct WmiBackend;

static WMI_LOCK: Mutex<()> = Mutex::new(());

impl WmiBackend {
    fn read(&self) -> Option<i32> {
        let _guard = WMI_LOCK.lock().ok()?;
        // 外付けモニターだけの PC では「サポートされていません」になる
        let services = connect().ok()?;
        let object = first_object(
            &services,
            "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE",
        )?;
        let mut value = VARIANT::default();
        // SAFETY: 受け取り先は手元の VARIANT
        unsafe { object.Get(w!("CurrentBrightness"), 0, &mut value, None, None) }.ok()?;
        i32::try_from(&value).ok().map(clamp)
    }

    fn write(&self, percent: i32) {
        let Ok(_guard) = WMI_LOCK.lock() else { return };
        if let Err(e) = Self::write_inner(percent) {
            crate::log::error(&format!("内蔵ディスプレイの明るさの書き込みに失敗: {e}"));
        }
    }

    fn write_inner(percent: i32) -> windows::core::Result<()> {
        let services = connect()?;
        let Some(instance) = first_object(
            &services,
            "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE",
        ) else {
            return Ok(());
        };
        let mut path = VARIANT::default();
        // SAFETY: 受け取り先は手元の VARIANT
        unsafe { instance.Get(w!("__PATH"), 0, &mut path, None, None)? };
        // SAFETY: __PATH は文字列（VT_BSTR）で返る。中身を写して使う
        let path: BSTR = unsafe { (*path.Anonymous.Anonymous.Anonymous.bstrVal).clone() };

        let mut class: Option<IWbemClassObject> = None;
        // SAFETY: 受け取り先は手元の変数
        unsafe {
            services.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                Some(&mut class),
                None,
            )?
        };
        let class = class.ok_or_else(windows::core::Error::empty)?;
        let mut input: Option<IWbemClassObject> = None;
        // SAFETY: 出力の型は使わないので null
        unsafe { class.GetMethod(w!("WmiSetBrightness"), 0, &mut input, std::ptr::null_mut())? };
        let params = unsafe {
            input
                .ok_or_else(windows::core::Error::empty)?
                .SpawnInstance(0)?
        };
        // 引数は (Timeout 秒, Brightness %)。Timeout は 0 で「ずっと」
        let timeout = VARIANT::from(0i32);
        let brightness = VARIANT::from(clamp(percent) as u8);
        // SAFETY: VARIANT は呼び出しの間生きている
        unsafe {
            params.Put(w!("Timeout"), 0, &timeout, 0)?;
            params.Put(w!("Brightness"), 0, &brightness, 0)?;
            services.ExecMethod(
                &path,
                &BSTR::from("WmiSetBrightness"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                &params,
                None,
                None,
            )
        }
    }
}

thread_local! {
    static COM_READY: bool = {
        // SAFETY: このスレッドで 1 回だけ初期化する（すでに初期化済みでも害はない）
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        true
    };
}

fn connect() -> windows::core::Result<IWbemServices> {
    COM_READY.with(|_| ());
    // SAFETY: COM はこのスレッドで初期化済み
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let services = locator.ConnectServer(
            &BSTR::from("root\\WMI"),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )?;
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )?;
        Ok(services)
    }
}

fn first_object(services: &IWbemServices, query: &str) -> Option<IWbemClassObject> {
    // SAFETY: COM の呼び出し。結果は手元に受け取る
    unsafe {
        let enumerator = services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let mut objects = [None];
        let mut returned = 0u32;
        let _ = enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned);
        if returned == 0 {
            None
        } else {
            objects[0].take()
        }
    }
}
