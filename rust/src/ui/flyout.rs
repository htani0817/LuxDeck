//! 通知領域のアイコンから開く小さなウィンドウ（モニターごとの明るさのスライダー）。

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GetForegroundWindow, HWND_TOPMOST, KillTimer, PostMessageW, SW_HIDE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
    WA_INACTIVE, WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN,
    WM_PAINT, WM_TIMER, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use super::edit::{self, Edits};
use super::gfx::{self, Align, BODY, BODY_STRONG, CAPTION, Canvas, Rect};
use super::glyph;
use super::surface::{Pointer, Surface, Ui};
use super::widgets::{self, P};
use crate::app::{self, App, WM_APP_CHECK_ACTIVE};
use crate::core::brightness;
use crate::win::menu::{Align as MenuAlign, Menu};
use crate::win::{self, TaskbarEdge};

const WIDTH: f32 = 440.0;
const MARGIN: f32 = 12.0;
const HEADER_H: f32 = 48.0;
const FOOTER_H: f32 = 49.0;
const GAP: f32 = 8.0;
const PLACEHOLDER_H: f32 = 68.0;
const POPUP_W: f32 = 292.0;
const UNSUPPORTED_TEXT: &str = "このモニターは PC から明るさを変えられません。モニター本体のメニューで DDC/CI をオンにすると使えることがあります。";
const POPUP_CAPTION: &str = "モニターごとの明るさを保存します。";

const TIMER_ANIM: usize = 10;
const TIMER_SPIN: usize = 11;

#[derive(Clone, PartialEq, Debug)]
pub enum Hit {
    Rescan,
    DisplaySettings,
    OpenSettings,
    AllSlider,
    Slider {
        id: String,
        contrast: bool,
    },
    Expand(String),
    More(String),
    Presets,
    NightLight,
    /// 保存の小窓の外（押すと閉じる）。
    PopupOutside,
    /// 保存の小窓の中（何もしない）。
    PopupInside,
    PopupSave,
}

#[derive(Clone, PartialEq)]
pub enum EditKey {
    PresetName,
}

pub struct Flyout {
    pub s: Surface<Hit>,
    edits: Edits<EditKey>,
    pub visible: bool,
    pub hidden_at: Option<Instant>,
    shown_at: Instant,
    edge: TaskbarEdge,
    anchor: POINT,
    scroll: f32,
    popup: bool,
    preview: bool,
    animating: bool,
}

impl Flyout {
    pub fn new(preview: bool) -> Flyout {
        // SAFETY: 登録したクラス
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                super::CLASS,
                windows::core::w!("LuxDeck"),
                WS_POPUP | WS_CLIPCHILDREN,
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
        Flyout {
            s: Surface::new(hwnd),
            edits: Edits::default(),
            visible: false,
            hidden_at: None,
            shown_at: Instant::now(),
            edge: TaskbarEdge::Bottom,
            anchor: POINT::default(),
            scroll: 0.0,
            popup: false,
            preview,
            animating: false,
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.popup = false;
        self.hidden_at = Some(Instant::now());
        self.edits.clear();
        // SAFETY: 自分のウィンドウ
        unsafe {
            let _ = ShowWindow(self.s.hwnd, SW_HIDE);
            let _ = KillTimer(Some(self.s.hwnd), TIMER_ANIM);
            let _ = KillTimer(Some(self.s.hwnd), TIMER_SPIN);
        }
        self.s.release();
    }
}

/// 中身の高さ（DIP）。
fn content_height(app: &App) -> f32 {
    let mut h = HEADER_H + 2.0;
    let mut cards = Vec::new();
    if app.service.all_slider(&app.settings).is_some() {
        cards.push(92.0);
    }
    for &i in &app.service.visible(&app.settings) {
        cards.push(card_height(app, i));
    }
    if cards.is_empty() {
        cards.push(PLACEHOLDER_H);
    }
    h += cards.iter().sum::<f32>() + GAP * (cards.len() as f32 - 1.0);
    h + 12.0 + FOOTER_H
}

fn card_height(app: &App, index: usize) -> f32 {
    let m = &app.service.all[index];
    let mut h = 10.0 + 36.0 + 8.0;
    if m.is_supported() {
        h += 6.0 + 32.0;
        if m.expanded && m.has_contrast {
            h += 2.0 + 32.0;
        }
    } else {
        h += 8.0 + gfx::wrapped_height(UNSUPPORTED_TEXT, CAPTION, WIDTH - 24.0 - 18.0 - 10.0) + 4.0;
    }
    h
}

/// タスクバーの位置に合わせて、通知領域のそばに置く。高さは中身に合わせ、入りきらなければスクロールさせる。
pub fn reposition(app: &mut App) {
    let (work, scale) = win::monitor_at(app.flyout.anchor);
    let width = (WIDTH * scale).round() as i32;
    let margin = (MARGIN * scale).round() as i32;
    let content = (content_height(app).max(160.0) * scale).ceil() as i32;
    let height = content.min(work.bottom - work.top - margin * 2);
    let f = &mut app.flyout;
    let x = if f.edge == TaskbarEdge::Left {
        work.left + margin
    } else {
        work.right - width - margin
    };
    let y = if f.edge == TaskbarEdge::Top {
        work.top + margin
    } else {
        work.bottom - height - margin
    };
    // SAFETY: 自分のウィンドウ
    unsafe {
        let _ = SetWindowPos(
            f.s.hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE,
        );
    }
    clamp_scroll(app);
    app.flyout.s.invalidate();
}

fn clamp_scroll(app: &mut App) {
    let (_, h) = app.flyout.s.size();
    let max = (content_height(app) - h).max(0.0);
    app.flyout.scroll = app.flyout.scroll.clamp(0.0, max);
}

/// 出す。anchor を渡したら、その点があるモニターにフォーカスを奪わずに出す（確認用）。
pub fn show(app: &mut App, anchor: Option<POINT>) {
    let f = &mut app.flyout;
    f.anchor = anchor.unwrap_or_else(win::cursor_pos);
    f.edge = win::taskbar_edge();
    f.scroll = 0.0;
    f.popup = false;
    f.visible = true;
    f.shown_at = Instant::now();
    f.animating = true;
    let hwnd = f.s.hwnd;
    reposition(app);
    // SAFETY: 自分のウィンドウ
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_SHOWWINDOW
                | SWP_NOACTIVATE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE,
        );
        if anchor.is_none() {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
        SetTimer(Some(hwnd), TIMER_ANIM, 10, None);
    }
    update_spinner(app);
}

fn update_spinner(app: &App) {
    let spinning =
        app.flyout.visible && app.service.scanning && app.service.visible(&app.settings).is_empty();
    // SAFETY: 自分のウィンドウ
    unsafe {
        if spinning {
            SetTimer(Some(app.flyout.s.hwnd), TIMER_SPIN, 16, None);
        } else {
            let _ = KillTimer(Some(app.flyout.s.hwnd), TIMER_SPIN);
        }
    }
}

fn hide(app: &mut App) {
    app.flyout.hide();
    app.on_flyout_hidden();
}

/// ExponentialEase（EaseOut、指数 6）。
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let ease_in = |x: f32| ((6.0 * x).exp() - 1.0) / (6.0f32.exp() - 1.0);
    1.0 - ease_in(1.0 - t)
}

/// ボタンの位置（クライアントの DIP）を画面の座標にする。
fn to_screen(hwnd: HWND, scale: f32, x: f32, y: f32) -> POINT {
    let mut p = POINT {
        x: (x * scale).round() as i32,
        y: (y * scale).round() as i32,
    };
    // SAFETY: 受け取り先は手元の変数
    let _ = unsafe { ClientToScreen(hwnd, &mut p) };
    p
}

pub fn handle(app: &mut App, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_PAINT => {
            paint(app);
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_TIMER => {
            match wparam.0 {
                TIMER_ANIM => {
                    if app.flyout.shown_at.elapsed() > Duration::from_millis(280) {
                        app.flyout.animating = false;
                        // SAFETY: 自分のタイマー
                        let _ = unsafe { KillTimer(Some(app.flyout.s.hwnd), TIMER_ANIM) };
                    }
                    app.flyout.s.invalidate();
                }
                TIMER_SPIN => {
                    update_spinner(app);
                    app.flyout.s.invalidate();
                }
                _ => {}
            }
            Some(LRESULT(0))
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                // フォーカスが移り終わってから確かめる（メニューを出したときなどは閉じない）
                // SAFETY: 自分のウィンドウ
                let _ = unsafe {
                    PostMessageW(
                        Some(app.flyout.s.hwnd),
                        WM_APP_CHECK_ACTIVE,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
            None
        }
        WM_APP_CHECK_ACTIVE => {
            // SAFETY: 値を返すだけ
            let foreground = unsafe { GetForegroundWindow() };
            if app.flyout.visible && !app.flyout.preview && foreground != app.flyout.s.hwnd {
                hide(app);
            }
            Some(LRESULT(0))
        }
        WM_CLOSE => {
            // Alt+F4 は閉じずに隠す
            hide(app);
            Some(LRESULT(0))
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            if app.flyout.popup {
                close_popup(app);
            } else {
                hide(app);
            }
            Some(LRESULT(0))
        }
        edit::WM_EDIT_KEY => {
            if wparam.0 as u16 == VK_RETURN.0 {
                save_popup(app);
            } else {
                close_popup(app);
            }
            Some(LRESULT(0))
        }
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if code == edit::EN_SETFOCUS || code == edit::EN_KILLFOCUS {
                app.flyout.s.invalidate();
            }
            Some(LRESULT(0))
        }
        WM_DPICHANGED => {
            if app.flyout.visible {
                reposition(app);
            }
            Some(LRESULT(0))
        }
        _ => {
            let event = app.flyout.s.pointer(msg, wparam, lparam)?;
            on_pointer(app, event);
            Some(LRESULT(0))
        }
    }
}

fn on_pointer(app: &mut App, event: Pointer<Hit>) {
    match event {
        Pointer::Down(hit, rect, p) => match hit {
            Hit::AllSlider | Hit::Slider { .. } => {
                app.flyout.s.ui.drag = Some((hit.clone(), rect));
                set_slider(app, &hit, widgets::slider_value(rect, p.0));
            }
            Hit::PopupOutside => close_popup(app),
            _ => {}
        },
        Pointer::Drag(hit, rect, p) => set_slider(app, &hit, widgets::slider_value(rect, p.0)),
        Pointer::Release(_) => {}
        Pointer::DownOutside => {
            // SAFETY: 自分のウィンドウ（入力欄からフォーカスを外す）
            let _ = unsafe { SetFocus(Some(app.flyout.s.hwnd)) };
        }
        Pointer::Click(hit) => on_click(app, hit),
        Pointer::Wheel(hit, delta) => match hit {
            Some(hit @ (Hit::AllSlider | Hit::Slider { .. })) => {
                // スライダーの上でホイールを回すと明るさを変える（刻みは設定の値）
                let current = slider_current(app, &hit);
                let next =
                    brightness::step(current, app.settings.general.step_percent, delta.signum());
                set_slider(app, &hit, next);
            }
            _ => {
                app.flyout.scroll -= delta as f32 / 120.0 * 48.0;
                clamp_scroll(app);
                app.flyout.s.invalidate();
            }
        },
    }
}

fn slider_current(app: &App, hit: &Hit) -> i32 {
    match hit {
        Hit::AllSlider => app.service.all_slider(&app.settings).unwrap_or(0),
        Hit::Slider { id, contrast } => app
            .service
            .all
            .iter()
            .find(|m| m.id() == id)
            .map(|m| if *contrast { m.contrast } else { m.brightness })
            .unwrap_or(0),
        _ => 0,
    }
}

fn set_slider(app: &mut App, hit: &Hit, value: i32) {
    match hit {
        Hit::AllSlider => app.set_all(value),
        Hit::Slider { id, contrast } => {
            if let Some(m) = app.service.all.iter_mut().find(|m| m.id() == id) {
                let changed = if *contrast {
                    m.set_contrast(value)
                } else {
                    m.set_brightness(value)
                };
                if changed {
                    app.on_brightness_changed();
                }
            }
        }
        _ => {}
    }
}

fn on_click(app: &mut App, hit: Hit) {
    let hwnd = app.flyout.s.hwnd;
    let scale = app.flyout.s.scale();
    match hit {
        Hit::Rescan => app.rescan(),
        Hit::DisplaySettings => {
            hide(app);
            win::open_uri("ms-settings:display");
        }
        Hit::OpenSettings => {
            hide(app);
            app.open_settings(None);
        }
        Hit::NightLight => {
            hide(app);
            win::open_uri("ms-settings:nightlight");
        }
        Hit::Expand(id) => {
            if let Some(m) = app.service.all.iter_mut().find(|m| m.id() == id) {
                m.expanded = !m.expanded;
            }
            reposition(app);
        }
        Hit::More(id) => {
            let Some(rect) = app
                .flyout
                .s
                .ui
                .regions
                .iter()
                .find(|r| r.hit == Hit::More(id.clone()))
                .map(|r| r.rect)
            else {
                return;
            };
            let supported = app
                .service
                .all
                .iter()
                .any(|m| m.id() == id && m.is_supported());
            let mut menu = Menu::default();
            if supported {
                let mut levels = Menu::default();
                for level in [0, 25, 50, 75, 100] {
                    let id = id.clone();
                    levels.add(format!("{level}%"), move |app: &mut App| {
                        if let Some(m) = app.service.all.iter_mut().find(|m| m.id() == id) {
                            m.set_brightness(level);
                        }
                        app.on_brightness_changed();
                    });
                }
                menu.add_submenu("明るさ", true, levels);
                menu.separator();
            }
            let hide_id = id.clone();
            menu.add(
                "このモニターを一覧から隠す",
                move |app: &mut App| {
                    app.settings.customization_mut(&hide_id).hidden = true;
                    app.settings_changed();
                },
            );
            menu.add(
                "名前を変える・隠したモニターを戻す...",
                |app: &mut App| {
                    hide(app);
                    app.open_settings(Some("monitors"));
                },
            );
            let at = to_screen(hwnd, scale, rect.right(), rect.bottom());
            app::show_menu(menu, hwnd, at, MenuAlign::TopRight);
        }
        Hit::Presets => {
            let Some(rect) = app
                .flyout
                .s
                .ui
                .regions
                .iter()
                .find(|r| r.hit == Hit::Presets)
                .map(|r| r.rect)
            else {
                return;
            };
            let mut menu = Menu::default();
            for preset in &app.settings.presets {
                let pid = preset.id.clone();
                menu.add(preset.name.clone(), move |app: &mut App| {
                    app.apply_preset(&pid, false)
                });
            }
            if app.settings.presets.is_empty() {
                menu.add_disabled("保存したプリセットはありません");
            }
            menu.separator();
            if app.service.capture(&app.settings).is_empty() {
                menu.add_disabled("今の明るさを保存...");
            } else {
                menu.add("今の明るさを保存...", |app: &mut App| {
                    app.flyout.popup = true;
                    app.flyout.s.invalidate();
                });
            }
            menu.add("プリセットを管理...", |app: &mut App| {
                hide(app);
                app.open_settings(Some("presets"));
            });
            let at = to_screen(hwnd, scale, rect.x, rect.y - 4.0);
            app::show_menu(menu, hwnd, at, MenuAlign::BottomLeft);
        }
        Hit::PopupSave => save_popup(app),
        _ => {}
    }
}

fn close_popup(app: &mut App) {
    app.flyout.popup = false;
    // SAFETY: 自分のウィンドウ
    let _ = unsafe { SetFocus(Some(app.flyout.s.hwnd)) };
    app.flyout.s.invalidate();
}

fn save_popup(app: &mut App) {
    let name = app
        .flyout
        .edits
        .hwnd(&EditKey::PresetName)
        .map(edit::text)
        .unwrap_or_default();
    close_popup(app);
    app.save_preset(&name);
}

fn paint(app: &mut App) {
    let anim = app.flyout.shown_at.elapsed().as_secs_f32() * 1000.0;
    let from = match app.flyout.edge {
        TaskbarEdge::Top => -24.0,
        TaskbarEdge::Left | TaskbarEdge::Right => 0.0,
        TaskbarEdge::Bottom => 24.0,
    };
    let (slide, alpha) = if app.flyout.animating {
        (
            from * (1.0 - ease_out(anim / 260.0)),
            (anim / 140.0).min(1.0),
        )
    } else {
        (0.0, 1.0)
    };
    let spin = (anim * 0.36) % 360.0;

    let App {
        flyout,
        settings,
        service,
        theme,
        ..
    } = app;
    let Flyout {
        s,
        edits,
        scroll,
        popup,
        ..
    } = flyout;
    let hwnd = s.hwnd;
    let dpi = s.dpi();
    let scale = dpi as f32 / 96.0;
    let (w, h) = s.size();
    let scroll = *scroll;
    let popup = *popup;
    edits.begin();
    s.paint(|c: &mut Canvas, ui: &mut Ui<Hit>| {
        c.clear(theme.background);
        c.alpha = alpha;
        let mut p = P { c, ui, t: theme };

        // ---- 見出し ----
        p.c.translate(0.0, slide);
        p.c.glyph(
            Rect::new(16.0, 0.0, 16.0, HEADER_H),
            glyph::BRIGHTNESS,
            16.0,
            theme.text,
        );
        p.text(
            Rect::new(42.0, 0.0, 200.0, HEADER_H),
            "明るさ",
            BODY_STRONG,
            theme.text,
        );
        let mut bx = w - 8.0 - 32.0;
        for (hit, g, tip) in [
            (Hit::OpenSettings, glyph::SETTINGS, "LuxDeck の設定"),
            (
                Hit::DisplaySettings,
                glyph::MONITOR,
                "Windows のディスプレイ設定",
            ),
            (Hit::Rescan, glyph::REFRESH, "モニターを探し直す"),
        ] {
            p.icon_button(Rect::new(bx, 10.0, 32.0, 32.0), g, 15.0, hit, tip);
            bx -= 36.0;
        }

        // ---- モニター一覧（はみ出す分はホイールでスクロール） ----
        let view = Rect::new(0.0, HEADER_H, w, (h - HEADER_H - FOOTER_H).max(0.0));
        p.c.push_clip(view);
        p.ui.clip = Some(view.offset(0.0, slide));
        p.c.translate(0.0, slide - scroll);
        let x = 12.0;
        let cw = w - 24.0;
        let mut y = HEADER_H + 2.0;
        let mut any = false;
        if let Some(value) = service.all_slider(settings) {
            any = true;
            let r = Rect::new(x, y, cw, 92.0);
            p.card(r);
            card_header(
                &mut p,
                r,
                glyph::MONITORS,
                "すべてのモニター",
                "動かすと、すべてのモニターを同じ明るさにします",
            );
            slider_row(
                &mut p,
                r,
                r.y + 10.0 + 36.0 + 6.0,
                glyph::BRIGHTNESS,
                value,
                Hit::AllSlider,
                true,
            );
            y += 92.0 + GAP;
        }
        for &i in &service.visible(settings) {
            any = true;
            let m = &service.all[i];
            let ch = {
                let mut ch = 10.0 + 36.0 + 8.0;
                if m.is_supported() {
                    ch += 6.0 + 32.0;
                    if m.expanded && m.has_contrast {
                        ch += 34.0;
                    }
                } else {
                    ch += 8.0 + gfx::wrapped_height(UNSUPPORTED_TEXT, CAPTION, cw - 28.0) + 4.0;
                }
                ch
            };
            let r = Rect::new(x, y, cw, ch);
            p.card(r);
            let name = m.name(settings).to_string();
            let sub = m.sub_name(settings);
            // 右側のボタン（メニュー・コントラスト・「メイン」）の幅を先に決める
            let more = Rect::new(r.right() - 6.0 - 32.0, r.y + 10.0 + 2.0, 32.0, 32.0);
            let mut right = more.x - 10.0;
            if m.has_contrast {
                let expand = Rect::new(right - 44.0, more.y, 44.0, 32.0);
                let hit = Hit::Expand(m.id().to_string());
                let fill = if p.ui.is_pressed(&hit) {
                    Some(theme.subtle_pressed)
                } else if p.ui.is_hover(&hit) {
                    Some(theme.subtle_hover)
                } else {
                    None
                };
                if let Some(fill) = fill {
                    p.c.fill_round(expand, widgets::CONTROL_RADIUS, fill);
                }
                p.c.glyph(
                    Rect::new(expand.x + 8.0, expand.y, 12.0, 32.0),
                    glyph::CONTRAST,
                    12.0,
                    theme.text,
                );
                let chevron = if m.expanded {
                    glyph::CHEVRON_UP
                } else {
                    glyph::CHEVRON_DOWN
                };
                p.c.glyph(
                    Rect::new(expand.x + 26.0, expand.y, 10.0, 32.0),
                    chevron,
                    10.0,
                    theme.text,
                );
                p.region(expand, hit, Some("コントラスト"));
                right = expand.x - 10.0;
            }
            if m.info.is_primary {
                let tw = gfx::measure(
                    "メイン",
                    gfx::TextStyle {
                        size: 11.0,
                        ..CAPTION
                    },
                )
                .ceil();
                let badge = Rect::new(right - tw - 16.0, more.y + 6.0, tw + 16.0, 19.0);
                p.c.fill_round(badge, 9.5, theme.accent);
                p.c.text(
                    badge,
                    "メイン",
                    gfx::TextStyle {
                        size: 11.0,
                        ..CAPTION
                    },
                    theme.on_accent,
                    Align::Center,
                );
                right = badge.x - 10.0;
            }
            card_header_text(
                &mut p,
                r,
                glyph::for_monitor(m.info.is_internal),
                &name,
                &sub,
                right,
            );
            p.icon_button(
                more,
                glyph::MORE,
                14.0,
                Hit::More(m.id().to_string()),
                "モニターのメニュー",
            );

            if m.is_supported() {
                let row = r.y + 10.0 + 36.0 + 6.0;
                let hit = Hit::Slider {
                    id: m.id().to_string(),
                    contrast: false,
                };
                slider_row(&mut p, r, row, glyph::BRIGHTNESS, m.brightness, hit, true);
                if m.expanded && m.has_contrast {
                    let hit = Hit::Slider {
                        id: m.id().to_string(),
                        contrast: true,
                    };
                    slider_row(
                        &mut p,
                        r,
                        row + 34.0,
                        glyph::CONTRAST,
                        m.contrast,
                        hit,
                        false,
                    );
                }
            } else {
                let tr = Rect::new(r.x + 14.0, r.y + 10.0 + 36.0 + 8.0, cw - 28.0, 100.0);
                p.c.text_wrapped(tr, UNSUPPORTED_TEXT, CAPTION, theme.text_secondary);
            }
            y += ch + GAP;
        }
        if !any {
            let r = Rect::new(x, y, cw, PLACEHOLDER_H);
            if service.scanning {
                let text = "モニターを探しています...";
                let tw = gfx::measure(text, BODY).ceil();
                let total = 16.0 + 10.0 + tw;
                let left = r.x + (r.w - total) / 2.0;
                p.spinner((left + 8.0, r.y + r.h / 2.0), 8.0, spin);
                p.c.text(
                    Rect::new(left + 26.0, r.y, tw + 1.0, r.h),
                    text,
                    BODY,
                    theme.text_secondary,
                    Align::Left,
                );
            } else {
                p.c.text(
                    r,
                    "モニターが見つかりません",
                    BODY,
                    theme.text_secondary,
                    Align::Center,
                );
            }
        }
        p.c.pop_clip();
        p.ui.clip = None;

        // ---- 下の帯 ----
        p.c.translate(0.0, slide);
        let fy = h - FOOTER_H;
        p.c.fill(Rect::new(0.0, fy, w, 1.0), theme.divider);
        let preset_w = P::<Hit>::button_width(
            "プリセット",
            Some(glyph::PRESETS),
            Some(glyph::CHEVRON_DOWN),
        );
        p.button(
            Rect::new(12.0, fy + 9.0, preset_w, 32.0),
            "プリセット",
            Some(glyph::PRESETS),
            Some(glyph::CHEVRON_DOWN),
            Hit::Presets,
            false,
            true,
        );
        let night_w = P::<Hit>::button_width("夜間モード", None, Some(glyph::OPEN_EXTERNAL));
        p.button(
            Rect::new(w - 12.0 - night_w, fy + 9.0, night_w, 32.0),
            "夜間モード",
            None,
            Some(glyph::OPEN_EXTERNAL),
            Hit::NightLight,
            false,
            true,
        );

        // ---- 今の明るさを保存する小窓 ----
        if popup {
            p.c.translate(0.0, 0.0);
            p.region(Rect::new(0.0, 0.0, w, h), Hit::PopupOutside, None);
            let inner = POPUP_W - 32.0;
            let caption_h = gfx::wrapped_height(POPUP_CAPTION, CAPTION, inner);
            let ph = 16.0 + 20.0 + 10.0 + caption_h + 10.0 + 32.0 + 10.0 + 32.0 + 16.0;
            let pr = Rect::new(12.0, (fy - 4.0 - ph).max(4.0), POPUP_W, ph);
            for i in 1..=4 {
                let k = i as f32 * 2.0;
                p.c.fill_round(
                    pr.inset(-k, -k + 2.0, -k, -k - 2.0),
                    8.0 + k,
                    gfx_shadow(theme.dark, i),
                );
            }
            p.c.fill_round(pr, 8.0, theme.card);
            p.c.stroke_round(pr, 8.0, theme.card_stroke, 1.0);
            p.region(pr, Hit::PopupInside, None);
            let mut yy = pr.y + 16.0;
            p.text(
                Rect::new(pr.x + 16.0, yy, inner, 20.0),
                "今の明るさをプリセットに保存",
                BODY_STRONG,
                theme.text,
            );
            yy += 30.0;
            p.c.text_wrapped(
                Rect::new(pr.x + 16.0, yy, inner, caption_h),
                POPUP_CAPTION,
                CAPTION,
                theme.text_secondary,
            );
            yy += caption_h + 10.0;
            let input = Rect::new(pr.x + 16.0, yy, inner, 32.0);
            let focused = edits.is_focused(&EditKey::PresetName);
            p.input_box(input, focused);
            let er = widgets::edit_rect(input, p.c, scale);
            let edit_hwnd = edits.place(
                hwnd,
                EditKey::PresetName,
                er,
                true,
                "",
                "例: 昼、夜、映画",
                dpi,
            );
            yy += 42.0;
            let sw = P::<Hit>::button_width("保存", None, None).max(64.0);
            p.button(
                Rect::new(pr.right() - 16.0 - sw, yy, sw, 32.0),
                "保存",
                None,
                None,
                Hit::PopupSave,
                true,
                true,
            );
            if !focused && !edit_hwnd.0.is_null() {
                // 開いたらすぐ名前を打てるように
                app::defer(move || {
                    // SAFETY: 入力欄は生きている（次に描くまで消さない）
                    let _ = unsafe { SetFocus(Some(edit_hwnd)) };
                });
            }
        }
    });
    edits.end();
}

fn gfx_shadow(dark: bool, i: i32) -> super::theme::Color {
    let base = if dark { 0.10 } else { 0.035 };
    super::theme::rgba(0x000000, base / i as f32)
}

/// カードの 1 行目（アイコン・名前・説明）。
fn card_header(p: &mut P<Hit>, r: Rect, glyph: char, name: &str, sub: &str) {
    card_header_text(p, r, glyph, name, sub, r.right() - 6.0);
}

fn card_header_text(p: &mut P<Hit>, r: Rect, glyph: char, name: &str, sub: &str, right: f32) {
    let t = p.t;
    let top = r.y + 10.0;
    p.c.glyph(Rect::new(r.x + 14.0, top, 18.0, 36.0), glyph, 18.0, t.text);
    let tx = r.x + 14.0 + 18.0 + 10.0;
    let tw = (right - tx).max(10.0);
    p.c.text(
        Rect::new(tx, top, tw, 20.0),
        name,
        BODY_STRONG,
        t.text,
        Align::Left,
    );
    p.c.text(
        Rect::new(tx, top + 20.0, tw, 16.0),
        sub,
        CAPTION,
        t.text_secondary,
        Align::Left,
    );
}

/// スライダーの行（アイコン・スライダー・値）。
fn slider_row(p: &mut P<Hit>, card: Rect, y: f32, glyph: char, value: i32, hit: Hit, strong: bool) {
    let t = p.t;
    let x = card.x + 12.0;
    let w = card.w - 12.0 - 6.0;
    p.c.glyph(Rect::new(x, y, 32.0, 32.0), glyph, 16.0, t.text);
    let slider = Rect::new(x + 34.0, y, w - 32.0 - 2.0 - 34.0 - 2.0 - 32.0 - 2.0, 32.0);
    p.slider(slider, value, hit);
    let vr = Rect::new(slider.right() + 2.0, y, 34.0, 32.0);
    p.c.text(
        vr,
        &value.to_string(),
        if strong { BODY_STRONG } else { BODY },
        t.text,
        Align::Right,
    );
}
