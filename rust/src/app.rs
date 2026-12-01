//! アプリ全体の状態と、ウィンドウのメッセージの振り分け。
//!
//! 状態（App）は UI スレッドの RefCell に 1 つだけ置く。メッセージの処理中に Windows が別のメッセージを
//! 同期で送ってくることがあるので、借りられないときは既定の処理に回し、メニューのように中でメッセージを
//! 回すもの（モーダル）は、借りを返してから defer で動かす。

use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, KillTimer, PostMessageW, PostQuitMessage, SetTimer, WM_APP,
    WM_CTLCOLOREDIT, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_HOTKEY, WM_INPUT, WM_PAINT,
    WM_SETTINGCHANGE, WM_TIMER, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::core::brightness::Preset;
use crate::core::hotkey::HotkeyAction;
use crate::core::settings::{AppSettings, SettingsStore};
use crate::log;
use crate::service::{OsdMessage, Service};
use crate::ui::{
    self, edit, flyout::Flyout, glyph, osd::Osd, settings::SettingsWindow, theme::Theme,
};
use crate::win::hotkey::Hotkeys;
use crate::win::menu::{Align, Menu};
use crate::win::tray::{self, Tray, TrayEvent};
use crate::win::{self, icon};

pub const WM_APP_RUN: u32 = WM_APP + 2;
pub const WM_APP_REPAINT: u32 = WM_APP + 3;
pub const WM_APP_CHECK_ACTIVE: u32 = WM_APP + 4;
pub const WM_APP_ACTIVATE: u32 = WM_APP + 5;

const TIMER_SAVE: usize = 1;
const TIMER_RESCAN: usize = 2;
const TIMER_TRAY: usize = 3;

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
type Job = Box<dyn FnOnce(&mut App) + Send>;
static QUEUE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static DEFERRED: RefCell<Vec<Box<dyn FnOnce()>>> = const { RefCell::new(Vec::new()) };
}

/// 裏のスレッドから UI スレッドへ処理を頼む。
pub fn post(job: impl FnOnce(&mut App) + Send + 'static) {
    if let Ok(mut queue) = QUEUE.lock() {
        queue.push(Box::new(job));
    }
    let hwnd = HWND(MAIN_HWND.load(Ordering::Acquire) as *mut _);
    // SAFETY: メインのウィンドウへ知らせるだけ
    let _ = unsafe { PostMessageW(Some(hwnd), WM_APP_RUN, WPARAM(0), LPARAM(0)) };
}

/// App を借りていない所で動かす（メニューなど、中でメッセージを回すもの）。
pub fn defer(f: impl FnOnce() + 'static) {
    DEFERRED.with(|d| d.borrow_mut().push(Box::new(f)));
}

/// App を借りて処理する。すでに借りられていれば何もしない。
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

fn run_deferred() {
    loop {
        // 外側で App を借りている最中なら、借りを返したあとに回す
        let free = APP.with(|cell| cell.try_borrow_mut().is_ok());
        if !free {
            return;
        }
        let Some(next) = DEFERRED.with(|d| {
            let mut d = d.borrow_mut();
            if d.is_empty() {
                None
            } else {
                Some(d.remove(0))
            }
        }) else {
            return;
        };
        next();
    }
}

/// メニューを出し、選ばれた項目を App を借りて実行する。
pub fn show_menu(menu: Menu, owner: HWND, at: POINT, align: Align) {
    defer(move || {
        if let Some(action) = menu.show(owner, at, align) {
            with_app(action);
        }
    });
}

pub fn install(app: App) {
    APP.with(|cell| *cell.borrow_mut() = Some(app));
}

pub fn uninstall() -> Option<App> {
    APP.with(|cell| cell.borrow_mut().take())
}

enum Outcome {
    Handled(Option<LRESULT>),
    Busy,
}

pub unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CTLCOLOREDIT {
        return edit::on_ctlcolor(wparam);
    }
    let outcome = APP.with(|cell| match cell.try_borrow_mut() {
        Ok(mut guard) => Outcome::Handled(
            guard
                .as_mut()
                .and_then(|app| app.handle(hwnd, msg, wparam, lparam)),
        ),
        Err(_) => Outcome::Busy,
    });
    run_deferred();
    match outcome {
        Outcome::Handled(Some(result)) => result,
        Outcome::Busy if msg == WM_PAINT => {
            // 描けなかったので、あとで描き直す
            // SAFETY: 自分のウィンドウ
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_REPAINT, WPARAM(0), LPARAM(0));
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        Outcome::Busy if msg == WM_APP_CHECK_ACTIVE => {
            // SAFETY: 自分のウィンドウ
            unsafe {
                let _ = PostMessageW(Some(hwnd), msg, wparam, lparam);
            }
            LRESULT(0)
        }
        // SAFETY: 既定の処理
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub struct App {
    pub main_hwnd: HWND,
    pub settings: AppSettings,
    store: SettingsStore,
    /// 見た目の確認用の起動（--preview-*）。トレイ・ホットキー・保存を使わない。
    pub preview: bool,
    pub service: Service,
    tray: Option<Tray>,
    pub hotkeys: Option<Hotkeys>,
    pub flyout: Flyout,
    pub osd: Osd,
    pub settings_window: Option<SettingsWindow>,
    pub theme: Theme,
    applied_theme: Option<(crate::core::settings::AppTheme, bool, [u32; 7])>,
}

impl App {
    pub fn new(preview: bool, theme_override: Option<crate::core::settings::AppTheme>) -> App {
        ui::register_class(Some(wndproc));
        // 通知を受け取るための見えないウィンドウ（メッセージ専用ウィンドウにはテーマ変更などが届かない）
        // SAFETY: 登録したクラス
        let main_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                ui::CLASS,
                windows::core::w!("LuxDeck"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .unwrap_or_default()
        };
        MAIN_HWND.store(main_hwnd.0 as isize, Ordering::Release);

        let store = SettingsStore::new(log::settings_file());
        let (mut settings, broken) = store.load();
        if let Some(path) = broken {
            log::error(&format!(
                "設定ファイルが壊れていたので退避しました: {}",
                path.display()
            ));
        }
        if let Some(theme) = theme_override {
            settings.general.theme = theme;
        }

        let dark = win::resolve_dark(settings.general.theme);
        let theme = Theme::new(dark);
        let mut app = App {
            main_hwnd,
            settings,
            store,
            preview,
            service: Service::new(),
            tray: None,
            hotkeys: None,
            flyout: Flyout::new(preview),
            osd: Osd::new(),
            settings_window: None,
            theme,
            applied_theme: None,
        };
        app.apply_theme();
        app.service.rescan();

        if !preview {
            let mut tray = Tray::new(main_hwnd);
            tray.update(None, "LuxDeck");
            app.tray = Some(tray);
            let mut hotkeys = Hotkeys::new(main_hwnd);
            hotkeys.apply(&app.settings.hotkeys);
            app.hotkeys = Some(hotkeys);
            if let Err(e) = win::startup::set(app.settings.general.launch_at_startup) {
                log::error(&format!("自動起動の登録に失敗: {e}"));
            }
            app.update_tray();
            if !app.settings.welcome_shown {
                // 初めて使う人はアイコンの場所が分からない（「^」の中に隠れることも多い）ので、一度だけ知らせる
                if let Some(tray) = &app.tray {
                    tray.notify(
                        "LuxDeck を起動しました",
                        "通知領域の太陽のアイコンをクリックすると、モニターの明るさを変えられます。見当たらないときはタスクバー右端の「^」の中を確認してください。",
                    );
                }
                app.settings.welcome_shown = true;
                app.schedule_save();
            }
            log::info("起動しました");
        }
        app
    }

    fn handle(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        if msg == WM_APP_REPAINT {
            // SAFETY: 自分のウィンドウ
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            return Some(LRESULT(0));
        }
        if hwnd == self.main_hwnd {
            return self.handle_main(msg, wparam, lparam);
        }
        if hwnd == self.flyout.s.hwnd {
            return ui::flyout::handle(self, msg, wparam, lparam);
        }
        if hwnd == self.osd.s.hwnd {
            return ui::osd::handle(self, msg, wparam, lparam);
        }
        if self
            .settings_window
            .as_ref()
            .is_some_and(|w| w.s.hwnd == hwnd)
        {
            return ui::settings::handle(self, msg, wparam, lparam);
        }
        None
    }

    fn handle_main(&mut self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_APP_RUN => {
                let jobs = QUEUE
                    .lock()
                    .map(|mut q| std::mem::take(&mut *q))
                    .unwrap_or_default();
                for job in jobs {
                    job(self);
                }
                Some(LRESULT(0))
            }
            WM_APP_ACTIVATE => {
                // 2 つめを起動しようとしたときは、動いている方のフライアウトを開く
                self.show_flyout(None);
                Some(LRESULT(0))
            }
            tray::CALLBACK_MESSAGE => {
                let event = self.tray.as_ref().and_then(|t| t.translate(wparam, lparam));
                match event {
                    Some(TrayEvent::Invoked) => self.toggle_flyout(),
                    Some(TrayEvent::ContextMenu(at)) => self.show_tray_menu(at),
                    None => {}
                }
                Some(LRESULT(0))
            }
            WM_INPUT => {
                if let Some(delta) = self
                    .tray
                    .as_ref()
                    .and_then(|t| t.wheel_from_raw_input(lparam))
                {
                    // トレイアイコンの上でホイールを回したときは OSD を出さない（アイコンの説明文で分かる）
                    let cursor = win::cursor_pos();
                    let _ =
                        self.service
                            .adjust(&self.settings, delta.signum(), (cursor.x, cursor.y));
                    self.on_brightness_changed();
                }
                None
            }
            WM_HOTKEY => {
                self.on_hotkey(wparam.0 as i32);
                Some(LRESULT(0))
            }
            WM_TIMER => {
                // SAFETY: 自分のタイマー
                let _ = unsafe { KillTimer(Some(self.main_hwnd), wparam.0) };
                match wparam.0 {
                    TIMER_SAVE => self.save_now(),
                    TIMER_RESCAN => self.service.rescan(),
                    TIMER_TRAY => self.update_tray(),
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE => {
                // テーマ・アクセントカラー・拡大率が変わったかもしれない
                self.apply_theme();
                self.schedule_tray();
                None
            }
            WM_DISPLAYCHANGE => {
                // モニターの抜き差しや解像度の変更は続けて何度も届くので、落ち着いてから探し直す
                self.start_timer(TIMER_RESCAN, 1500);
                None
            }
            WM_ENDSESSION => {
                self.save_now();
                None
            }
            _ => {
                if let Some(tray) = &mut self.tray
                    && msg == tray.taskbar_created
                {
                    // エクスプローラーが再起動した
                    tray.on_taskbar_created();
                    self.update_tray();
                }
                None
            }
        }
    }

    fn start_timer(&self, id: usize, ms: u32) {
        // SAFETY: 自分のウィンドウ
        unsafe { SetTimer(Some(self.main_hwnd), id, ms, None) };
    }

    // ---- 設定 ----

    /// 設定を変えたあとに呼ぶ。少し待ってから保存し、テーマ・ホットキー・画面に反映する。
    pub fn settings_changed(&mut self) {
        self.apply_theme();
        if let Some(hotkeys) = &mut self.hotkeys {
            hotkeys.apply(&self.settings.hotkeys);
        }
        self.schedule_save();
        self.schedule_tray();
        self.invalidate_all();
        if self.flyout.visible {
            ui::flyout::reposition(self);
        }
    }

    pub fn schedule_save(&self) {
        if !self.preview {
            self.start_timer(TIMER_SAVE, 800);
        }
    }

    fn save_now(&mut self) {
        if self.preview {
            return;
        }
        // SAFETY: 自分のタイマー
        let _ = unsafe { KillTimer(Some(self.main_hwnd), TIMER_SAVE) };
        if let Err(e) = self.store.save(&self.settings) {
            log::error(&format!("設定の保存に失敗: {e}"));
        }
    }

    /// 設定のテーマ（と Windows の明暗・アクセントカラー）を、すべてのウィンドウとメニューに当てる。
    pub fn apply_theme(&mut self) {
        let dark = win::resolve_dark(self.settings.general.theme);
        let palette = win::accent_palette();
        let key = (self.settings.general.theme, dark, palette);
        if self.applied_theme == Some(key) {
            return;
        }
        self.applied_theme = Some(key);
        self.theme = Theme::new(dark);
        ui::set_dark(dark);
        edit::set_colors(&self.theme);
        win::set_menu_theme(self.settings.general.theme);
        ui::apply_frame(self.flyout.s.hwnd, dark, true, None);
        ui::apply_frame(self.osd.s.hwnd, dark, true, None);
        if let Some(w) = &self.settings_window {
            ui::apply_frame(w.s.hwnd, dark, false, Some(self.theme.background));
        }
        self.invalidate_all();
    }

    pub fn invalidate_all(&self) {
        self.flyout.s.invalidate();
        self.osd.s.invalidate();
        if let Some(w) = &self.settings_window {
            w.s.invalidate();
        }
    }

    // ---- モニター ----

    /// 検出が終わったとき（service から呼ばれる）。
    pub fn on_monitors_changed(&mut self) {
        self.schedule_tray();
        if self.flyout.visible {
            ui::flyout::reposition(self);
        }
        self.invalidate_all();
    }

    /// 明るさが変わったとき。
    pub fn on_brightness_changed(&mut self) {
        self.schedule_tray();
        self.flyout.s.invalidate();
        if let Some(w) = &self.settings_window {
            w.s.invalidate();
        }
    }

    pub fn rescan(&mut self) {
        self.service.rescan();
        self.invalidate_all();
        if self.flyout.visible {
            ui::flyout::reposition(self);
        }
    }

    pub fn apply_preset(&mut self, preset_id: &str, show_osd: bool) {
        let Some(preset) = self
            .settings
            .presets
            .iter()
            .find(|p| p.id == preset_id)
            .cloned()
        else {
            return;
        };
        self.service.apply_preset(&self.settings, &preset);
        self.on_brightness_changed();
        if show_osd {
            self.show_osd(OsdMessage {
                glyph: glyph::PRESETS,
                text: format!("プリセット: {}", preset.name),
                value: None,
            });
        }
    }

    /// 今の明るさをプリセットにして保存する。名前が空なら「プリセット N」。
    pub fn save_preset(&mut self, name: &str) {
        let name = name.trim();
        let name = if name.is_empty() {
            format!("プリセット {}", self.settings.presets.len() + 1)
        } else {
            name.to_string()
        };
        let preset = Preset::capture(&name, self.service.capture(&self.settings));
        self.settings.presets.push(preset);
        self.settings_changed();
    }

    pub fn set_all(&mut self, percent: i32) {
        self.service.set_all(&self.settings, percent);
        self.on_brightness_changed();
    }

    // ---- トレイ ----

    fn schedule_tray(&self) {
        if self.tray.is_some() {
            self.start_timer(TIMER_TRAY, 100);
        }
    }

    fn update_tray(&mut self) {
        let tooltip = self.service.tooltip(&self.settings);
        let Some(tray) = &mut self.tray else { return };
        let color = if win::is_taskbar_light() {
            0x1A1A1A
        } else {
            0xFFFFFF
        };
        let icon = icon::render_glyph(glyph::BRIGHTNESS, color, win::small_icon_size());
        tray.update(icon, &tooltip);
    }

    fn show_tray_menu(&mut self, at: POINT) {
        let has_supported = self.service.has_supported(&self.settings);
        let mut menu = Menu::default();
        let mut levels = Menu::default();
        for level in [0, 25, 50, 75, 100] {
            levels.add(format!("{level}%"), move |app: &mut App| app.set_all(level));
        }
        menu.add_submenu("すべてのモニターの明るさ", has_supported, levels);
        let mut presets = Menu::default();
        for preset in &self.settings.presets {
            let id = preset.id.clone();
            presets.add(preset.name.clone(), move |app: &mut App| {
                app.apply_preset(&id, false)
            });
        }
        menu.add_submenu(
            "プリセット",
            has_supported && !self.settings.presets.is_empty(),
            presets,
        );
        menu.separator();
        menu.add("モニターを探し直す", |app: &mut App| app.rescan());
        menu.add("Windows のディスプレイ設定", |_: &mut App| {
            win::open_uri("ms-settings:display")
        });
        menu.add("LuxDeck の設定", |app: &mut App| app.open_settings(None));
        menu.separator();
        menu.add("終了", |app: &mut App| app.quit());
        show_menu(menu, self.main_hwnd, at, Align::BottomRight);
    }

    // ---- ホットキー ----

    fn on_hotkey(&mut self, id: i32) {
        let Some(binding_id) = self
            .hotkeys
            .as_ref()
            .and_then(|h| h.binding_id(id))
            .map(str::to_string)
        else {
            return;
        };
        let Some(binding) = self
            .settings
            .hotkeys
            .iter()
            .find(|b| b.id == binding_id)
            .cloned()
        else {
            return;
        };
        match binding.action {
            HotkeyAction::ToggleFlyout => self.toggle_flyout(),
            HotkeyAction::BrightnessUp | HotkeyAction::BrightnessDown => {
                let direction = if binding.action == HotkeyAction::BrightnessUp {
                    1
                } else {
                    -1
                };
                let cursor = win::cursor_pos();
                let message = self
                    .service
                    .adjust(&self.settings, direction, (cursor.x, cursor.y));
                self.on_brightness_changed();
                self.show_osd(message);
            }
            HotkeyAction::ApplyPreset => {
                if let Some(preset_id) = binding.preset_id {
                    self.apply_preset(&preset_id, true);
                }
            }
            HotkeyAction::OpenSettings => self.open_settings(None),
        }
    }

    fn show_osd(&mut self, message: OsdMessage) {
        if self.settings.general.show_osd {
            let at = win::cursor_pos();
            self.osd.show(message, at);
        }
    }

    // ---- ウィンドウ ----

    pub fn toggle_flyout(&mut self) {
        if self.flyout.visible {
            self.flyout.hide();
            return;
        }
        // アイコンを押した瞬間にフライアウトが外れて閉じたばかりなら、開き直さない（押すたびに閉じて開くのを防ぐ）
        if self
            .flyout
            .hidden_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(300))
        {
            return;
        }
        self.show_flyout(None);
    }

    /// フライアウトを出す。anchor を渡すと、その点があるモニターへフォーカスを奪わずに出す（確認用）。
    pub fn show_flyout(&mut self, anchor: Option<POINT>) {
        self.service.refresh_values();
        ui::flyout::show(self, anchor);
    }

    pub fn open_settings(&mut self, page: Option<&str>) {
        self.open_settings_at(page, None);
    }

    pub fn open_settings_at(&mut self, page: Option<&str>, anchor: Option<POINT>) {
        if self.flyout.visible {
            self.flyout.hide();
        }
        if self.settings_window.is_none() {
            self.settings_window = Some(SettingsWindow::new(&self.theme));
        }
        if let Some(window) = &mut self.settings_window {
            if let Some(page) = page {
                window.navigate(page);
            }
            window.show(anchor);
        }
    }

    /// 設定ウィンドウが閉じられたとき。
    pub fn on_settings_closed(&mut self) {
        if let Some(window) = self.settings_window.take()
            && window.recording()
            && let Some(h) = &mut self.hotkeys
        {
            h.resume(&self.settings.hotkeys);
        }
        if self.preview {
            self.quit();
        }
    }

    pub fn on_flyout_hidden(&mut self) {
        if self.preview {
            self.quit();
        }
    }

    pub fn quit(&mut self) {
        log::info("終了します");
        self.save_now();
        self.flyout.hide();
        self.osd.hide();
        self.tray = None;
        self.hotkeys = None;
        // SAFETY: メッセージループを終わらせる
        unsafe { PostQuitMessage(0) };
    }

    /// 終了の後始末（メッセージループを抜けたあと）。書き込み待ちを書き終えてから閉じる。
    pub fn shutdown(mut self) {
        let started = Instant::now();
        self.settings_window = None;
        self.service.shutdown();
        if started.elapsed() > Duration::from_millis(500) {
            log::info(&format!(
                "終了の書き込み待ちに {} ms",
                started.elapsed().as_millis()
            ));
        }
    }
}
