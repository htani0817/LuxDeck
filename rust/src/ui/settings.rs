//! 設定ウィンドウ（一般・ホットキー・モニター・プリセット・バージョン情報）。

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_BACK, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, MINMAXINFO, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_NOACTIVATE,
    SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow, WA_INACTIVE, WM_ACTIVATE,
    WM_CLOSE, WM_COMMAND, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP,
    WM_PAINT, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
};

use super::edit::{self, Edits};
use super::gfx::{self, Align, BODY, BODY_STRONG, CAPTION, Canvas, Rect, TITLE};
use super::glyph;
use super::surface::{Pointer, Surface, Ui};
use super::theme::Theme;
use super::widgets::{self, P};
use crate::app::{self, App};
use crate::core::hotkey::{Gesture, HotkeyAction, HotkeyBinding, Modifiers, is_modifier_key};
use crate::core::settings::{AdjustTarget, AppTheme};
use crate::log;
use crate::win;
use crate::win::menu::{Align as MenuAlign, Menu};

const NAV_W: f32 = 240.0;
const WINDOW_W: f32 = 1040.0;
const WINDOW_H: f32 = 760.0;
const MIN_W: f32 = 820.0;
const MIN_H: f32 = 560.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    General,
    Hotkeys,
    Monitors,
    Presets,
    About,
}

impl Page {
    const MAIN: [Page; 4] = [Page::General, Page::Hotkeys, Page::Monitors, Page::Presets];

    fn title(self) -> &'static str {
        match self {
            Page::General => "一般",
            Page::Hotkeys => "ホットキー",
            Page::Monitors => "モニター",
            Page::Presets => "プリセット",
            Page::About => "バージョン情報",
        }
    }

    fn glyph(self) -> char {
        match self {
            Page::General => glyph::SETTINGS,
            Page::Hotkeys => glyph::KEYBOARD,
            Page::Monitors => glyph::MONITOR,
            Page::Presets => glyph::PRESETS,
            Page::About => glyph::INFO,
        }
    }

    fn from_name(name: &str) -> Option<Page> {
        match name {
            "general" => Some(Page::General),
            "hotkeys" => Some(Page::Hotkeys),
            "monitors" => Some(Page::Monitors),
            "presets" => Some(Page::Presets),
            "about" => Some(Page::About),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Hit {
    Nav(Page),
    Theme,
    Startup,
    AllSlider,
    StepDown,
    StepUp,
    AdjustTarget,
    ShowOsd,
    HotkeyAction(String),
    HotkeyPreset(String),
    Recorder(String),
    HotkeyEnabled(String),
    HotkeyDelete(String),
    AddHotkey,
    MonitorVisible(String),
    Rescan,
    PresetApply(String),
    PresetOverwrite(String),
    PresetDelete(String),
    SavePreset,
    OpenFolder,
    Quit,
}

#[derive(Clone, PartialEq, Debug)]
pub enum EditKey {
    MonitorName(String),
    PresetName(String),
}

pub struct SettingsWindow {
    pub s: Surface<Hit>,
    edits: Edits<EditKey>,
    page: Page,
    scroll: f32,
    /// 前に描いたときの中身の高さ（スクロールの上限に使う）。
    content_h: f32,
    /// キーの割り当てを録っているホットキーの ID。
    recording: Option<String>,
    /// 録っている間に押されている修飾キー。
    partial: Modifiers,
    /// 修飾キーなしで普通のキーが押された。
    invalid: bool,
    placed: bool,
}

impl SettingsWindow {
    pub fn new(theme: &Theme) -> SettingsWindow {
        // SAFETY: 登録したクラス
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                super::CLASS,
                windows::core::w!("LuxDeck の設定"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                None,
                None,
            )
            .unwrap_or_default()
        };
        super::apply_frame(hwnd, theme.dark, false, Some(theme.background));
        SettingsWindow {
            s: Surface::new(hwnd),
            edits: Edits::default(),
            page: Page::General,
            scroll: 0.0,
            content_h: 0.0,
            recording: None,
            partial: Modifiers::NONE,
            invalid: false,
            placed: false,
        }
    }

    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }

    pub fn navigate(&mut self, page: &str) {
        if let Some(page) = Page::from_name(page) {
            self.go(page);
        }
    }

    fn go(&mut self, page: Page) {
        self.page = page;
        self.scroll = 0.0;
        self.edits.clear();
        self.s.invalidate();
    }

    /// 出す。anchor を渡したら、その点があるモニターの真ん中にフォーカスを奪わずに出す（確認用）。
    pub fn show(&mut self, anchor: Option<POINT>) {
        let hwnd = self.s.hwnd;
        if !self.placed {
            self.placed = true;
            let at = anchor.unwrap_or_else(win::cursor_pos);
            let (work, scale) = win::monitor_at(at);
            let ww = work.right - work.left;
            let wh = work.bottom - work.top;
            let w = ((WINDOW_W * scale).round() as i32).min(ww);
            let h = ((WINDOW_H * scale).round() as i32).min(wh);
            let x = work.left + (ww - w) / 2;
            let y = work.top + (wh - h) / 2;
            // SAFETY: 自分のウィンドウ
            let _ = unsafe { SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
        }
        // SAFETY: 自分のウィンドウ
        unsafe {
            if anchor.is_some() {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(hwnd);
            }
        }
        self.s.invalidate();
    }
}

fn window(app: &mut App) -> Option<&mut SettingsWindow> {
    app.settings_window.as_mut()
}

// ---- メッセージ ----

pub fn handle(app: &mut App, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_PAINT => {
            paint(app);
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_CLOSE => {
            commit_focused(app);
            app.on_settings_closed();
            Some(LRESULT(0))
        }
        WM_GETMINMAXINFO => {
            let scale = window(app)?.s.scale();
            // SAFETY: Windows が渡す構造体
            if let Some(info) = unsafe { (lparam.0 as *mut MINMAXINFO).as_mut() } {
                info.ptMinTrackSize.x = (MIN_W * scale).round() as i32;
                info.ptMinTrackSize.y = (MIN_H * scale).round() as i32;
            }
            Some(LRESULT(0))
        }
        WM_DPICHANGED => {
            let w = window(app)?;
            // SAFETY: Windows が渡す、新しい拡大率に合わせた位置
            if let Some(r) = unsafe { (lparam.0 as *const RECT).as_ref() } {
                let _ = unsafe {
                    SetWindowPos(
                        w.s.hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                };
            }
            w.s.invalidate();
            Some(LRESULT(0))
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE && window(app)?.recording.is_some() {
                // ほかのウィンドウへ移ったら、録るのをやめる
                stop_recording(app, None);
            }
            None
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if window(app)?.recording.is_some() => {
            on_record_key(app, wparam.0 as u32);
            Some(LRESULT(0))
        }
        WM_KEYUP | WM_SYSKEYUP if window(app)?.recording.is_some() => {
            let w = window(app)?;
            w.partial = current_modifiers();
            w.s.invalidate();
            Some(LRESULT(0))
        }
        edit::WM_EDIT_KEY => {
            let w = window(app)?;
            let key = w.edits.key(lparam.0 as u16)?;
            if wparam.0 as u16 == VK_RETURN.0 {
                commit_focused(app);
            } else if wparam.0 as u16 == VK_ESCAPE.0 {
                // 打ちかけた名前を捨てて元に戻す
                let current = current_text(app, &key);
                if let Some(w) = window(app) {
                    w.edits.set_text(&key, &current);
                }
            }
            focus_window(app);
            Some(LRESULT(0))
        }
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let id = (wparam.0 & 0xFFFF) as u16;
            let w = window(app)?;
            if code == edit::EN_KILLFOCUS
                && let Some(key) = w.edits.key(id)
                && let Some(hwnd) = w.edits.hwnd(&key)
            {
                let text = edit::text(hwnd);
                commit_edit(app, key, text);
            }
            if (code == edit::EN_SETFOCUS || code == edit::EN_KILLFOCUS)
                && let Some(w) = window(app)
            {
                w.s.invalidate();
            }
            Some(LRESULT(0))
        }
        _ => {
            let event = window(app)?.s.pointer(msg, wparam, lparam)?;
            on_pointer(app, event);
            Some(LRESULT(0))
        }
    }
}

fn current_modifiers() -> Modifiers {
    // SAFETY: 値を返すだけ
    let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
    let mut m = Modifiers::NONE;
    if down(VK_CONTROL.0) {
        m |= Modifiers::CONTROL;
    }
    if down(VK_MENU.0) {
        m |= Modifiers::ALT;
    }
    if down(VK_SHIFT.0) {
        m |= Modifiers::SHIFT;
    }
    if down(VK_LWIN.0) || down(VK_RWIN.0) {
        m |= Modifiers::WIN;
    }
    m
}

fn on_record_key(app: &mut App, vk: u32) {
    let modifiers = current_modifiers();
    if vk == VK_ESCAPE.0 as u32 {
        stop_recording(app, None);
    } else if vk == VK_BACK.0 as u32 && modifiers.is_empty() {
        // Backspace だけを押したら割り当てを外す
        stop_recording(
            app,
            Some(Gesture {
                modifiers: Modifiers::NONE,
                vk: 0,
            }),
        );
    } else if is_modifier_key(vk) {
        if let Some(w) = window(app) {
            w.partial = modifiers;
            w.invalid = false;
            w.s.invalidate();
        }
    } else {
        let gesture = Gesture { modifiers, vk };
        if gesture.is_valid() {
            stop_recording(app, Some(gesture));
        } else if let Some(w) = window(app) {
            w.invalid = true;
            w.partial = Modifiers::NONE;
            w.s.invalidate();
        }
    }
}

fn start_recording(app: &mut App, id: String) {
    let Some(w) = window(app) else { return };
    w.recording = Some(id);
    w.partial = Modifiers::NONE;
    w.invalid = false;
    w.s.invalidate();
    if let Some(h) = &mut app.hotkeys {
        h.suspend();
    }
    focus_window(app);
}

/// 録るのをやめる。gesture を渡したら、そのキーを割り当てる。
fn stop_recording(app: &mut App, gesture: Option<Gesture>) {
    let Some(w) = window(app) else { return };
    let Some(id) = w.recording.take() else { return };
    w.partial = Modifiers::NONE;
    w.invalid = false;
    if let Some(g) = gesture
        && let Some(b) = app.settings.hotkeys.iter_mut().find(|b| b.id == id)
    {
        b.modifiers = g.modifiers;
        b.virtual_key = g.vk;
    }
    if let Some(h) = &mut app.hotkeys {
        h.resume(&app.settings.hotkeys);
    }
    app.settings_changed();
}

/// フォーカスを設定ウィンドウ本体へ移す（App を返したあとで。入力欄の確定の知らせを受け取れるように）。
fn focus_window(app: &mut App) {
    let Some(w) = window(app) else { return };
    let hwnd = w.s.hwnd;
    app::defer(move || {
        // SAFETY: 自分のウィンドウ
        let _ = unsafe { SetFocus(Some(hwnd)) };
    });
}

/// 入力欄に今の値として出す文字。
fn current_text(app: &App, key: &EditKey) -> String {
    match key {
        EditKey::MonitorName(id) => app.settings.display_name(id).unwrap_or("").to_string(),
        EditKey::PresetName(id) => app
            .settings
            .presets
            .iter()
            .find(|p| &p.id == id)
            .map(|p| p.name.clone())
            .unwrap_or_default(),
    }
}

/// フォーカスがある入力欄の文字を確定する。
fn commit_focused(app: &mut App) {
    let Some(w) = window(app) else { return };
    if let Some((key, hwnd)) = w.edits.focused() {
        let text = edit::text(hwnd);
        commit_edit(app, key, text);
    }
}

fn commit_edit(app: &mut App, key: EditKey, text: String) {
    let name = text.trim().to_string();
    match key {
        EditKey::MonitorName(id) => {
            // 空にすると、モニターが名乗る機種名に戻る
            let value = if name.is_empty() { None } else { Some(name) };
            if app.settings.display_name(&id).map(str::to_string) != value {
                app.settings.customization_mut(&id).display_name = value;
                app.settings_changed();
            }
        }
        EditKey::PresetName(id) => {
            let Some(preset) = app.settings.presets.iter_mut().find(|p| p.id == id) else {
                return;
            };
            if name.is_empty() {
                // 名前は空にできない。元に戻す
                let old = preset.name.clone();
                if let Some(w) = window(app) {
                    w.edits.set_text(&EditKey::PresetName(id), &old);
                }
            } else if preset.name != name {
                preset.name = name;
                app.settings_changed();
            }
        }
    }
}

fn on_pointer(app: &mut App, event: Pointer<Hit>) {
    match event {
        Pointer::Down(..) | Pointer::DownOutside => {
            // 入力欄の外を押したら、打っていた名前を確定する
            let editing = window(app).is_some_and(|w| w.edits.focused().is_some());
            if editing {
                commit_focused(app);
                focus_window(app);
            }
        }
        Pointer::Click(hit) => on_click(app, hit),
        Pointer::Wheel(_, delta) => {
            let Some(w) = window(app) else { return };
            let (_, h) = w.s.size();
            w.scroll =
                (w.scroll - delta as f32 / 120.0 * 64.0).clamp(0.0, (w.content_h - h).max(0.0));
            w.s.invalidate();
        }
        Pointer::Drag(..) | Pointer::Release(_) => {}
    }
}

/// 押した部品の下に一覧（メニュー）を出す。
fn popup(app: &mut App, hit: &Hit, menu: Menu) {
    let Some(w) = window(app) else { return };
    let Some(rect) =
        w.s.ui
            .regions
            .iter()
            .find(|r| &r.hit == hit)
            .map(|r| r.rect)
    else {
        return;
    };
    let scale = w.s.scale();
    let hwnd = w.s.hwnd;
    let mut p = POINT {
        x: (rect.x * scale).round() as i32,
        y: ((rect.bottom() + 2.0) * scale).round() as i32,
    };
    // SAFETY: 受け取り先は手元の変数
    let _ = unsafe { ClientToScreen(hwnd, &mut p) };
    app::show_menu(menu, hwnd, p, MenuAlign::TopLeft);
}

fn binding_mut<'a>(app: &'a mut App, id: &str) -> Option<&'a mut HotkeyBinding> {
    app.settings.hotkeys.iter_mut().find(|b| b.id == id)
}

fn on_click(app: &mut App, hit: Hit) {
    match &hit {
        Hit::Nav(page) => {
            if window(app).is_some_and(|w| w.recording.is_some()) {
                stop_recording(app, None);
            }
            if let Some(w) = window(app) {
                w.go(*page);
            }
        }
        Hit::Theme => {
            let current = app.settings.general.theme;
            let mut menu = Menu::default();
            for (theme, label) in [
                (AppTheme::System, "システムに合わせる"),
                (AppTheme::Dark, "ダーク"),
                (AppTheme::Light, "ライト"),
            ] {
                menu.add_checked(label, current == theme, move |app: &mut App| {
                    app.settings.general.theme = theme;
                    app.settings_changed();
                });
            }
            popup(app, &hit, menu);
        }
        Hit::Startup => {
            let on = !app.settings.general.launch_at_startup;
            app.settings.general.launch_at_startup = on;
            if !app.preview
                && let Err(e) = win::startup::set(on)
            {
                log::error(&format!("自動起動の登録に失敗: {e}"));
            }
            app.settings_changed();
        }
        Hit::AllSlider => {
            app.settings.general.show_all_monitors_slider =
                !app.settings.general.show_all_monitors_slider;
            app.settings_changed();
        }
        Hit::StepDown | Hit::StepUp => {
            let delta = if hit == Hit::StepUp { 1 } else { -1 };
            let step = &mut app.settings.general.step_percent;
            *step = (*step + delta).clamp(1, 25);
            app.settings_changed();
        }
        Hit::AdjustTarget => {
            let current = app.settings.general.adjust_target;
            let mut menu = Menu::default();
            for (target, label) in [
                (AdjustTarget::All, "すべてのモニター"),
                (AdjustTarget::UnderCursor, "マウスポインターがあるモニター"),
            ] {
                menu.add_checked(label, current == target, move |app: &mut App| {
                    app.settings.general.adjust_target = target;
                    app.settings_changed();
                });
            }
            popup(app, &hit, menu);
        }
        Hit::ShowOsd => {
            app.settings.general.show_osd = !app.settings.general.show_osd;
            app.settings_changed();
        }
        Hit::HotkeyAction(id) => {
            let Some(current) = binding_mut(app, id).map(|b| b.action) else {
                return;
            };
            let mut menu = Menu::default();
            for (action, label) in HotkeyAction::ALL {
                let id = id.clone();
                menu.add_checked(label, current == action, move |app: &mut App| {
                    if let Some(b) = binding_mut(app, &id) {
                        b.action = action;
                    }
                    app.settings_changed();
                });
            }
            popup(app, &hit, menu);
        }
        Hit::HotkeyPreset(id) => {
            let current = binding_mut(app, id).and_then(|b| b.preset_id.clone());
            let mut menu = Menu::default();
            for preset in &app.settings.presets {
                let id = id.clone();
                let pid = preset.id.clone();
                menu.add_checked(
                    preset.name.clone(),
                    current.as_deref() == Some(preset.id.as_str()),
                    move |app: &mut App| {
                        if let Some(b) = binding_mut(app, &id) {
                            b.preset_id = Some(pid);
                        }
                        app.settings_changed();
                    },
                );
            }
            if app.settings.presets.is_empty() {
                menu.add_disabled("保存したプリセットはありません");
            }
            popup(app, &hit, menu);
        }
        Hit::Recorder(id) => {
            let same = window(app).is_some_and(|w| w.recording.as_deref() == Some(id.as_str()));
            if same {
                stop_recording(app, None);
            } else {
                stop_recording(app, None);
                start_recording(app, id.clone());
            }
        }
        Hit::HotkeyEnabled(id) => {
            if let Some(b) = binding_mut(app, id) {
                b.enabled = !b.enabled;
            }
            app.settings_changed();
        }
        Hit::HotkeyDelete(id) => {
            if window(app).is_some_and(|w| w.recording.as_deref() == Some(id.as_str())) {
                stop_recording(app, None);
            }
            app.settings.hotkeys.retain(|b| &b.id != id);
            app.settings_changed();
        }
        Hit::AddHotkey => {
            app.settings.hotkeys.push(HotkeyBinding {
                action: HotkeyAction::BrightnessUp,
                ..Default::default()
            });
            app.settings_changed();
        }
        Hit::MonitorVisible(id) => {
            let c = app.settings.customization_mut(id);
            c.hidden = !c.hidden;
            app.settings_changed();
        }
        Hit::Rescan => app.rescan(),
        Hit::PresetApply(id) => app.apply_preset(id, false),
        Hit::PresetOverwrite(id) => {
            let current = app.service.capture(&app.settings);
            if let Some(preset) = app.settings.presets.iter_mut().find(|p| &p.id == id) {
                preset.monitors = current
                    .into_iter()
                    .map(|(k, v)| (k, crate::core::brightness::clamp(v)))
                    .collect();
            }
            app.settings_changed();
        }
        Hit::PresetDelete(id) => {
            app.settings.presets.retain(|p| &p.id != id);
            // 消したプリセットを指していたホットキーは「プリセットを選択」に戻す
            for b in &mut app.settings.hotkeys {
                if b.preset_id.as_deref() == Some(id.as_str()) {
                    b.preset_id = None;
                }
            }
            app.settings_changed();
        }
        Hit::SavePreset => app.save_preset(""),
        Hit::OpenFolder => {
            let dir = log::data_dir();
            let _ = std::fs::create_dir_all(&dir);
            win::open_uri(&dir.display().to_string());
        }
        Hit::Quit => app.quit(),
    }
}

// ---- 描画 ----

/// 描くときに持ち回る、入力欄を置くための情報。
struct Ctx<'a> {
    edits: &'a mut Edits<EditKey>,
    hwnd: HWND,
    dpi: u32,
    scale: f32,
    view: Rect,
}

/// 上から順に積んでいく位置。
struct L {
    x: f32,
    w: f32,
    y: f32,
}

fn toggle_width(labels: (&str, &str)) -> f32 {
    40.0 + 12.0
        + gfx::measure(labels.0, BODY)
            .max(gfx::measure(labels.1, BODY))
            .ceil()
}

fn section(p: &mut P<Hit>, l: &mut L, text: &str) {
    l.y += 20.0;
    p.text(
        Rect::new(l.x + 1.0, l.y, l.w, 20.0),
        text,
        BODY_STRONG,
        p.t.text,
    );
    l.y += 26.0;
}

fn note(p: &mut P<Hit>, l: &mut L, text: &str) {
    let h = gfx::wrapped_height(text, CAPTION, l.w - 2.0);
    p.c.text_wrapped(
        Rect::new(l.x + 2.0, l.y, l.w - 2.0, h),
        text,
        CAPTION,
        p.t.text_secondary,
    );
    l.y += h + 8.0;
}

/// 設定の 1 項目（アイコン・見出し・説明）。control_w は右側の操作の幅。戻り値はカードの枠。
fn card(p: &mut P<Hit>, l: &mut L, icon: char, header: &str, desc: &str, control_w: f32) -> Rect {
    let t = p.t;
    let text_x = l.x + 16.0 + 20.0 + 16.0;
    let text_w = (l.right() - 16.0 - control_w - 16.0 - text_x).max(80.0);
    let desc_h = if desc.is_empty() {
        0.0
    } else {
        gfx::wrapped_height(desc, CAPTION, text_w)
    };
    let h = (12.0 + 20.0 + desc_h + 12.0).max(68.0);
    let r = Rect::new(l.x, l.y, l.w, h);
    p.card(r);
    p.c.glyph(Rect::new(l.x + 16.0, r.y, 20.0, h), icon, 20.0, t.text);
    let top = r.y + (h - 20.0 - desc_h) / 2.0;
    p.c.text(
        Rect::new(text_x, top, text_w, 20.0),
        header,
        BODY,
        t.text,
        Align::Left,
    );
    if desc_h > 0.0 {
        p.c.text_wrapped(
            Rect::new(text_x, top + 20.0, text_w, desc_h),
            desc,
            CAPTION,
            t.text_secondary,
        );
    }
    l.y += h + 4.0;
    r
}

impl L {
    fn right(&self) -> f32 {
        self.x + self.w
    }
}

/// 入力欄（枠を描き、中に EDIT を置く）。スクロールで見えなくなったら EDIT を隠す。
fn edit_box(
    p: &mut P<Hit>,
    ctx: &mut Ctx,
    r: Rect,
    key: EditKey,
    initial: &str,
    placeholder: &str,
) {
    let focused = ctx.edits.is_focused(&key);
    p.input_box(r, focused);
    let shown = r.offset(p.c.dx, p.c.dy);
    let visible = shown.y >= ctx.view.y && shown.bottom() <= ctx.view.bottom();
    let er = widgets::edit_rect(r, p.c, ctx.scale);
    ctx.edits
        .place(ctx.hwnd, key, er, visible, initial, placeholder, ctx.dpi);
}

fn paint(app: &mut App) {
    let App {
        settings_window,
        settings,
        service,
        theme,
        hotkeys,
        ..
    } = app;
    let Some(w) = settings_window.as_mut() else {
        return;
    };
    let SettingsWindow {
        s,
        edits,
        page,
        scroll,
        content_h,
        recording,
        partial,
        invalid,
        ..
    } = w;
    let hwnd = s.hwnd;
    let dpi = s.dpi();
    let scale = dpi as f32 / 96.0;
    let (ww, wh) = s.size();
    *scroll = scroll.clamp(0.0, (*content_h - wh).max(0.0));
    let scroll_y = *scroll;
    let page = *page;
    let results = hotkeys.as_ref().map(|h| &h.results);
    let rec = RecordState {
        id: recording.as_deref(),
        partial: *partial,
        invalid: *invalid,
    };
    edits.begin();
    let view = Rect::new(NAV_W, 0.0, (ww - NAV_W).max(0.0), wh);
    let mut ctx = Ctx {
        edits,
        hwnd,
        dpi,
        scale,
        view,
    };
    let mut total = 0.0;
    s.paint(|c: &mut Canvas, ui: &mut Ui<Hit>| {
        c.clear(theme.background);
        let mut p = P { c, ui, t: theme };
        draw_nav(&mut p, page, wh);

        p.c.push_clip(view);
        p.ui.clip = Some(view);
        p.c.translate(0.0, -scroll_y);
        let cw = (ww - NAV_W - 72.0).clamp(200.0, 1000.0);
        let mut l = L {
            x: NAV_W + 36.0,
            w: cw,
            y: 8.0 + 12.0,
        };
        p.c.text(
            Rect::new(l.x, l.y, l.w, 40.0),
            page.title(),
            TITLE,
            theme.text,
            Align::Left,
        );
        l.y += 40.0 + 16.0;
        match page {
            Page::General => draw_general(&mut p, &mut l, settings),
            Page::Hotkeys => draw_hotkeys(&mut p, &mut l, settings, results, &rec),
            Page::Monitors => draw_monitors(&mut p, &mut l, &mut ctx, settings, service),
            Page::Presets => draw_presets(&mut p, &mut l, &mut ctx, settings, service),
            Page::About => draw_about(&mut p, &mut l),
        }
        total = l.y + 36.0;
        p.c.pop_clip();
        p.ui.clip = None;
    });
    ctx.edits.end();
    *content_h = total;
}

struct RecordState<'a> {
    id: Option<&'a str>,
    partial: Modifiers,
    invalid: bool,
}

fn draw_nav(p: &mut P<Hit>, page: Page, h: f32) {
    let t = p.t;
    let item = |p: &mut P<Hit>, y: f32, target: Page| {
        let r = Rect::new(4.0, y, NAV_W - 8.0, 36.0);
        let hit = Hit::Nav(target);
        let selected = page == target;
        let fill = if p.ui.is_pressed(&hit) {
            Some(t.subtle_pressed)
        } else if selected || p.ui.is_hover(&hit) {
            Some(t.subtle_hover)
        } else {
            None
        };
        if let Some(fill) = fill {
            p.c.fill_round(r, widgets::CONTROL_RADIUS, fill);
        }
        if selected {
            p.c.fill_round(Rect::new(r.x, r.y + 10.0, 3.0, 16.0), 1.5, t.accent);
        }
        p.c.glyph(
            Rect::new(r.x + 14.0, r.y, 16.0, 36.0),
            target.glyph(),
            16.0,
            t.text,
        );
        p.c.text(
            Rect::new(r.x + 46.0, r.y, r.w - 52.0, 36.0),
            target.title(),
            BODY,
            t.text,
            Align::Left,
        );
        p.region(r, hit, None);
    };
    let mut y = 12.0;
    for target in Page::MAIN {
        item(p, y, target);
        y += 40.0;
    }
    item(p, (h - 8.0 - 36.0).max(y + 8.0), Page::About);
}

fn draw_general(p: &mut P<Hit>, l: &mut L, settings: &crate::core::settings::AppSettings) {
    let t = p.t;
    let g = &settings.general;

    section(p, l, "外観");
    let theme_label = match g.theme {
        AppTheme::System => "システムに合わせる",
        AppTheme::Dark => "ダーク",
        AppTheme::Light => "ライト",
    };
    let combo_w = 200.0;
    let r = card(
        p,
        l,
        glyph::THEME,
        "テーマ",
        "ダークは黒、ライトは白の背景で表示します。",
        combo_w,
    );
    p.combo(
        Rect::new(
            r.right() - 16.0 - combo_w,
            r.y + (r.h - 32.0) / 2.0,
            combo_w,
            32.0,
        ),
        theme_label,
        false,
        Hit::Theme,
    );

    section(p, l, "起動");
    let on_off = ("オン", "オフ");
    let tw = toggle_width(on_off);
    let r = card(
        p,
        l,
        glyph::POWER,
        "Windows の起動時に LuxDeck を開始する",
        "サインインすると通知領域に常駐します。",
        tw,
    );
    p.toggle(
        r.right() - 16.0,
        r.y + r.h / 2.0,
        g.launch_at_startup,
        on_off,
        Hit::Startup,
    );

    section(p, l, "フライアウト");
    let r = card(
        p,
        l,
        glyph::MONITORS,
        "「すべてのモニター」のスライダーを表示する",
        "明るさを変えられるモニターが 2 台以上あるとき、一番上にまとめて動かすスライダーを出します。",
        tw,
    );
    p.toggle(
        r.right() - 16.0,
        r.y + r.h / 2.0,
        g.show_all_monitors_slider,
        on_off,
        Hit::AllSlider,
    );

    section(p, l, "ホイールとホットキー");
    let stepper_w = 128.0;
    let r = card(
        p,
        l,
        glyph::STEP,
        "1 段で変える明るさ（%）",
        "トレイアイコン・スライダーの上でホイールを回したときと、明るさのホットキーで使います。",
        stepper_w,
    );
    let box_r = Rect::new(
        r.right() - 16.0 - stepper_w,
        r.y + (r.h - 32.0) / 2.0,
        stepper_w,
        32.0,
    );
    p.c.fill_round(box_r, widgets::CONTROL_RADIUS, t.input);
    p.c.stroke_round(box_r, widgets::CONTROL_RADIUS, t.control_stroke, 1.0);
    p.c.text(
        Rect::new(box_r.x + 12.0, box_r.y, 40.0, 32.0),
        &g.step_percent.to_string(),
        BODY,
        t.text,
        Align::Left,
    );
    p.icon_button(
        Rect::new(box_r.right() - 64.0, box_r.y, 32.0, 32.0),
        glyph::REMOVE,
        12.0,
        Hit::StepDown,
        "小さくする",
    );
    p.icon_button(
        Rect::new(box_r.right() - 32.0, box_r.y, 32.0, 32.0),
        glyph::ADD,
        12.0,
        Hit::StepUp,
        "大きくする",
    );

    let target_label = match g.adjust_target {
        AdjustTarget::All => "すべてのモニター",
        AdjustTarget::UnderCursor => "マウスポインターがあるモニター",
    };
    let target_w = 280.0;
    let r = card(
        p,
        l,
        glyph::MONITOR,
        "変えるモニター",
        "トレイアイコンの上でのホイールと、明るさのホットキーで変えるモニターです。",
        target_w,
    );
    p.combo(
        Rect::new(
            r.right() - 16.0 - target_w,
            r.y + (r.h - 32.0) / 2.0,
            target_w,
            32.0,
        ),
        target_label,
        false,
        Hit::AdjustTarget,
    );

    let r = card(
        p,
        l,
        glyph::MONITOR,
        "画面下に通知（OSD）を表示する",
        "ホットキーで明るさやプリセットを変えたときに表示します。",
        tw,
    );
    p.toggle(
        r.right() - 16.0,
        r.y + r.h / 2.0,
        g.show_osd,
        on_off,
        Hit::ShowOsd,
    );
}

fn draw_hotkeys(
    p: &mut P<Hit>,
    l: &mut L,
    settings: &crate::core::settings::AppSettings,
    results: Option<&std::collections::HashMap<String, bool>>,
    rec: &RecordState,
) {
    let t = p.t;
    note(
        p,
        l,
        "ほかのアプリを使っている最中でも効きます。入力欄を押してからキーを押すと割り当てられます（Backspace で解除）。明るさの上げ下げは、押し続けると続けて変わります。",
    );
    l.y += 4.0;
    let on_off = ("オン", "オフ");
    let tw = toggle_width(on_off);
    for b in &settings.hotkeys {
        let recording = rec.id == Some(b.id.as_str());
        let rec_text = if recording {
            if rec.invalid {
                "Ctrl・Alt・Shift・Win のどれかと組み合わせてください".to_string()
            } else if !rec.partial.is_empty() {
                format!(
                    "{} + ...",
                    Gesture {
                        modifiers: rec.partial,
                        vk: 0
                    }
                )
            } else {
                "キーを押してください（Esc で取り消し）".to_string()
            }
        } else {
            b.gesture().to_string()
        };
        let rec_w = (gfx::measure(&rec_text, BODY).ceil() + 22.0 + 22.0).max(200.0);
        let right_w = rec_w + 12.0 + tw + 12.0 + 32.0;
        let avail = l.w - 16.0 - 12.0 - right_w - 16.0;
        let show_preset = b.action == HotkeyAction::ApplyPreset;
        let side_by_side = !show_preset || avail >= 240.0 + 8.0 + 200.0;
        let action_w = avail.clamp(160.0, 240.0);
        let failed = b.enabled && results.and_then(|r| r.get(&b.id)) == Some(&false);
        let mut inner: f32 = 32.0;
        if show_preset && !side_by_side {
            inner += 8.0 + 32.0;
        }
        if failed {
            inner += 4.0 + 16.0;
        }
        let h = (12.0 + inner + 12.0).max(56.0);
        let r = Rect::new(l.x, l.y, l.w, h);
        p.card(r);

        // 左: する操作（とプリセット）
        let top = r.y + 12.0;
        p.combo(
            Rect::new(r.x + 16.0, top, action_w, 32.0),
            b.action.label(),
            false,
            Hit::HotkeyAction(b.id.clone()),
        );
        if show_preset {
            let name = b
                .preset_id
                .as_deref()
                .and_then(|id| settings.presets.iter().find(|p| p.id == id))
                .map(|p| p.name.as_str());
            let pr = if side_by_side {
                Rect::new(r.x + 16.0 + action_w + 8.0, top, 200.0, 32.0)
            } else {
                Rect::new(r.x + 16.0, top + 40.0, action_w, 32.0)
            };
            p.combo(
                pr,
                name.unwrap_or("プリセットを選択"),
                name.is_none(),
                Hit::HotkeyPreset(b.id.clone()),
            );
        }
        if failed {
            let ey = r.bottom() - 12.0 - 16.0;
            p.c.text(
                Rect::new(r.x + 16.0, ey, l.w - 32.0 - right_w, 16.0),
                "このキーはほかのアプリが使っているため登録できませんでした",
                CAPTION,
                t.critical,
                Align::Left,
            );
        }

        // 右: キー・オンオフ・削除
        let cy = r.y + h / 2.0;
        let del = Rect::new(r.right() - 12.0 - 32.0, cy - 16.0, 32.0, 32.0);
        p.icon_button(
            del,
            glyph::DELETE,
            14.0,
            Hit::HotkeyDelete(b.id.clone()),
            "削除",
        );
        let toggle_right = del.x - 12.0;
        p.toggle(
            toggle_right,
            cy,
            b.enabled,
            on_off,
            Hit::HotkeyEnabled(b.id.clone()),
        );
        let rr = Rect::new(toggle_right - tw - 12.0 - rec_w, cy - 16.0, rec_w, 32.0);
        let hit = Hit::Recorder(b.id.clone());
        if recording {
            p.input_box(rr, true);
        } else {
            let fill = if p.ui.is_pressed(&hit) {
                t.control_pressed
            } else if p.ui.is_hover(&hit) {
                t.control_hover
            } else {
                t.control
            };
            p.c.fill_round(rr, widgets::CONTROL_RADIUS, fill);
            p.c.stroke_round(rr, widgets::CONTROL_RADIUS, t.control_stroke, 1.0);
        }
        p.c.glyph(
            Rect::new(rr.x + 11.0, rr.y, 14.0, 32.0),
            glyph::KEYBOARD,
            14.0,
            t.text_secondary,
        );
        let color = if recording || b.virtual_key == 0 {
            t.text_secondary
        } else {
            t.text
        };
        p.c.text(
            Rect::new(rr.x + 33.0, rr.y, rr.w - 44.0, 32.0),
            &rec_text,
            BODY,
            color,
            Align::Left,
        );
        p.region(rr, hit, None);

        l.y += h + 4.0;
    }
    l.y += 8.0;
    let bw = P::<Hit>::button_width("ホットキーを追加", Some(glyph::ADD), None);
    p.button(
        Rect::new(l.x, l.y, bw, 32.0),
        "ホットキーを追加",
        Some(glyph::ADD),
        None,
        Hit::AddHotkey,
        false,
        true,
    );
    l.y += 32.0;
}

fn draw_monitors(
    p: &mut P<Hit>,
    l: &mut L,
    ctx: &mut Ctx,
    settings: &crate::core::settings::AppSettings,
    service: &crate::service::Service,
) {
    let t = p.t;
    note(
        p,
        l,
        "名前を空にすると、モニターが名乗る機種名に戻ります。隠したモニターはフライアウトに出ず、ホイール・ホットキー・プリセットでも変わりません。",
    );
    l.y += 4.0;
    if service.all.is_empty() {
        let text = if service.scanning {
            "モニターを探しています..."
        } else {
            "モニターが見つかりません。"
        };
        p.text(
            Rect::new(l.x + 2.0, l.y, l.w, 20.0),
            text,
            BODY,
            t.text_secondary,
        );
        l.y += 28.0;
    }
    let labels = ("表示", "隠す");
    let tw = toggle_width(labels);
    let edit_w = 220.0;
    for m in &service.all {
        let desc = if m.is_supported() {
            let contrast = if m.has_contrast {
                "（コントラストも変更可）"
            } else {
                ""
            };
            format!("{}・{}{}", m.info.label, m.kind(), contrast)
        } else {
            format!(
                "{}・明るさを変えられません（モニター本体のメニューで DDC/CI をオンにすると使えることがあります）",
                m.info.label
            )
        };
        let control_w = edit_w + 16.0 + tw;
        let r = card(
            p,
            l,
            glyph::for_monitor(m.info.is_internal),
            m.default_name(),
            &desc,
            control_w,
        );
        let cy = r.y + r.h / 2.0;
        let visible = !settings.is_hidden(m.id());
        p.toggle(
            r.right() - 16.0,
            cy,
            visible,
            labels,
            Hit::MonitorVisible(m.id().to_string()),
        );
        let er = Rect::new(
            r.right() - 16.0 - tw - 16.0 - edit_w,
            cy - 16.0,
            edit_w,
            32.0,
        );
        let initial = settings.display_name(m.id()).unwrap_or("");
        edit_box(
            p,
            ctx,
            er,
            EditKey::MonitorName(m.id().to_string()),
            initial,
            m.default_name(),
        );
    }

    section(p, l, "見つからないとき");
    let bw = P::<Hit>::button_width("モニターを探し直す", Some(glyph::REFRESH), None);
    p.button(
        Rect::new(l.x, l.y, bw, 32.0),
        "モニターを探し直す",
        Some(glyph::REFRESH),
        None,
        Hit::Rescan,
        false,
        true,
    );
    l.y += 32.0;
}

fn draw_presets(
    p: &mut P<Hit>,
    l: &mut L,
    ctx: &mut Ctx,
    settings: &crate::core::settings::AppSettings,
    service: &crate::service::Service,
) {
    let t = p.t;
    note(
        p,
        l,
        "モニターごとの明るさに名前を付けて保存し、フライアウトの「プリセット」・右クリックメニュー・ホットキーから呼び出せます。保存したときにつながっていなかったモニターと、隠したモニターは変えません。",
    );
    l.y += 4.0;
    if settings.presets.is_empty() {
        p.text(
            Rect::new(l.x + 2.0, l.y, l.w, 20.0),
            "プリセットはまだありません。",
            BODY,
            t.text_secondary,
        );
        l.y += 28.0;
    }
    let apply_w = P::<Hit>::button_width("適用", None, None).max(64.0);
    let right_w = apply_w + 8.0 + 32.0 + 4.0 + 32.0;
    for preset in &settings.presets {
        let parts: Vec<String> = preset
            .monitors
            .iter()
            .map(|(id, percent)| {
                let name = service
                    .all
                    .iter()
                    .find(|m| m.id().eq_ignore_ascii_case(id))
                    .map(|m| m.name(settings).to_string())
                    .unwrap_or_else(|| "（未接続のモニター）".to_string());
                format!("{name} {percent}%")
            })
            .collect();
        let desc = if parts.is_empty() {
            "モニターの値がありません".to_string()
        } else {
            parts.join("・")
        };
        let left_w = (l.w - 16.0 - 16.0 - right_w - 16.0).max(200.0);
        let desc_h = gfx::wrapped_height(&desc, CAPTION, left_w);
        let h = 12.0 + 32.0 + 4.0 + desc_h + 12.0;
        let r = Rect::new(l.x, l.y, l.w, h);
        p.card(r);
        let er = Rect::new(r.x + 16.0, r.y + 12.0, left_w.min(320.0), 32.0);
        edit_box(
            p,
            ctx,
            er,
            EditKey::PresetName(preset.id.clone()),
            &preset.name,
            "",
        );
        p.c.text_wrapped(
            Rect::new(r.x + 16.0, r.y + 12.0 + 32.0 + 4.0, left_w, desc_h),
            &desc,
            CAPTION,
            t.text_secondary,
        );

        let cy = r.y + h / 2.0;
        let del = Rect::new(r.right() - 16.0 - 32.0, cy - 16.0, 32.0, 32.0);
        p.icon_button(
            del,
            glyph::DELETE,
            14.0,
            Hit::PresetDelete(preset.id.clone()),
            "削除",
        );
        let over = Rect::new(del.x - 4.0 - 32.0, cy - 16.0, 32.0, 32.0);
        p.icon_button(
            over,
            glyph::REFRESH,
            14.0,
            Hit::PresetOverwrite(preset.id.clone()),
            "今の明るさで上書き",
        );
        let apply = Rect::new(over.x - 8.0 - apply_w, cy - 16.0, apply_w, 32.0);
        p.button(
            apply,
            "適用",
            None,
            None,
            Hit::PresetApply(preset.id.clone()),
            true,
            true,
        );
        l.y += h + 4.0;
    }
    l.y += 8.0;
    let enabled = !service.capture(settings).is_empty();
    let bw = P::<Hit>::button_width("今の明るさを保存", Some(glyph::ADD), None);
    p.button(
        Rect::new(l.x, l.y, bw, 32.0),
        "今の明るさを保存",
        Some(glyph::ADD),
        None,
        Hit::SavePreset,
        false,
        enabled,
    );
    l.y += 32.0;
}

fn draw_about(p: &mut P<Hit>, l: &mut L) {
    let t = p.t;
    let version = format!(
        "バージョン {}\nWindows 11 向けのモニター明るさ調整",
        env!("CARGO_PKG_VERSION")
    );
    card(p, l, glyph::BRIGHTNESS, "LuxDeck", &version, 0.0);

    section(p, l, "データの場所");
    let dir = log::data_dir().display().to_string();
    let open_w = P::<Hit>::button_width("開く", None, None).max(64.0);
    let r = card(p, l, glyph::FOLDER, "設定とログのフォルダー", &dir, open_w);
    p.button(
        Rect::new(
            r.right() - 16.0 - open_w,
            r.y + (r.h - 32.0) / 2.0,
            open_w,
            32.0,
        ),
        "開く",
        None,
        None,
        Hit::OpenFolder,
        false,
        true,
    );

    section(p, l, "終了");
    let quit_w = P::<Hit>::button_width("終了", None, None).max(64.0);
    let r = card(
        p,
        l,
        glyph::POWER,
        "LuxDeck を終了する",
        "通知領域のアイコンも消えます。モニターの明るさはそのまま残ります。",
        quit_w,
    );
    p.button(
        Rect::new(
            r.right() - 16.0 - quit_w,
            r.y + (r.h - 32.0) / 2.0,
            quit_w,
            32.0,
        ),
        "終了",
        None,
        None,
        Hit::Quit,
        false,
        true,
    );

    section(p, l, "注意");
    note(
        p,
        l,
        "外付けモニターの明るさは DDC/CI（PC からモニターの設定を変える仕組み）で変えます。モニター本体のメニューで DDC/CI がオフになっているもの、USB ドック・変換アダプター・KVM スイッチ経由のものは変えられないことがあります。ノート PC の画面は Windows の機能（WMI）で変えます。",
    );
    let _ = t;
}
