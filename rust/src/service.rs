//! モニターの一覧と明るさ。モニターとのやり取り（DDC/CI・WMI）は遅いので裏のスレッドで行い、
//! 結果だけを UI スレッドで反映する。

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::app::{self, App};
use crate::core::brightness::{self, Preset, clamp};
use crate::core::settings::{AdjustTarget, AppSettings};
use crate::log;
use crate::win::backend::Backend;
use crate::win::display::{self, DisplayInfo};

/// 裏のスレッドは短い処理だけなので、スタックは小さくする（常駐中のメモリを減らすため）。
pub fn spawn(f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(f);
}

/// スライダーを動かしている間の書き込みをまとめる。書いている最中に来た値は最後の 1 つだけを残し、
/// 書き終わったらそれを書く（DDC/CI は 1 回に数十ミリ秒かかるため、全部送ると遅れて追いかけてくる）。
pub struct Writer {
    state: Mutex<WriterState>,
    idle: Condvar,
    backend: Arc<Backend>,
    contrast: bool,
    label: String,
}

#[derive(Default)]
struct WriterState {
    pending: Option<i32>,
    running: bool,
}

impl Writer {
    fn new(backend: Arc<Backend>, contrast: bool, label: String) -> Arc<Writer> {
        Arc::new(Writer {
            state: Mutex::default(),
            idle: Condvar::new(),
            backend,
            contrast,
            label,
        })
    }

    fn post(self: &Arc<Self>, value: i32) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        state.pending = Some(value);
        if state.running {
            return;
        }
        state.running = true;
        let this = Arc::clone(self);
        spawn(move || this.run());
    }

    fn run(&self) {
        loop {
            let value = {
                let Ok(mut state) = self.state.lock() else {
                    return;
                };
                match state.pending.take() {
                    Some(v) => v,
                    None => {
                        state.running = false;
                        self.idle.notify_all();
                        return;
                    }
                }
            };
            let started = Instant::now();
            if self.contrast {
                self.backend.write_contrast(value);
            } else {
                self.backend.write_brightness(value);
            }
            if started.elapsed() > Duration::from_secs(2) {
                log::info(&format!(
                    "{} の書き込みに {} ms かかりました",
                    self.label,
                    started.elapsed().as_millis()
                ));
            }
        }
    }

    fn is_busy(&self) -> bool {
        self.state.lock().map(|s| s.running).unwrap_or(false)
    }

    /// 書き込み待ちが無くなるまで待つ（接続を閉じる前に使う）。
    fn wait_idle(&self, timeout: Duration) {
        if let Ok(state) = self.state.lock() {
            let _ = self.idle.wait_timeout_while(state, timeout, |s| s.running);
        }
    }
}

/// フライアウトのモニター 1 枚分。
pub struct Monitor {
    pub info: DisplayInfo,
    backend: Option<Arc<Backend>>,
    brightness_writer: Option<Arc<Writer>>,
    contrast_writer: Option<Arc<Writer>>,
    pub brightness: i32,
    pub contrast: i32,
    pub has_contrast: bool,
    /// コントラストの行を開いているか。
    pub expanded: bool,
    /// 値を変えるたびに増える番号。読み直した値を反映するとき、読み始めてから変えられていたら捨てる。
    pub edit_version: u32,
}

impl Monitor {
    fn new(info: DisplayInfo, probe: Option<(Backend, i32, Option<i32>)>) -> Monitor {
        let mut monitor = Monitor {
            info,
            backend: None,
            brightness_writer: None,
            contrast_writer: None,
            brightness: 0,
            contrast: 0,
            has_contrast: false,
            expanded: false,
            edit_version: 0,
        };
        if let Some((backend, brightness, contrast)) = probe {
            let backend = Arc::new(backend);
            let label = &monitor.info.label;
            monitor.brightness_writer = Some(Writer::new(
                backend.clone(),
                false,
                format!("{label} の明るさ"),
            ));
            monitor.contrast_writer = Some(Writer::new(
                backend.clone(),
                true,
                format!("{label} のコントラスト"),
            ));
            monitor.backend = Some(backend);
            monitor.brightness = brightness;
            monitor.has_contrast = contrast.is_some();
            monitor.contrast = contrast.unwrap_or(0);
        }
        monitor
    }

    pub fn id(&self) -> &str {
        &self.info.id
    }

    pub fn is_supported(&self) -> bool {
        self.backend.is_some()
    }

    pub fn kind(&self) -> &'static str {
        self.backend.as_ref().map(|b| b.kind()).unwrap_or("非対応")
    }

    /// 名前を変えていないときの名前（機種名、取れなければ「ディスプレイ 1 (メイン)」）。
    pub fn default_name(&self) -> &str {
        if self.info.friendly_name.trim().is_empty() {
            &self.info.label
        } else {
            &self.info.friendly_name
        }
    }

    pub fn name<'a>(&'a self, settings: &'a AppSettings) -> &'a str {
        settings
            .display_name(self.id())
            .unwrap_or(self.default_name())
    }

    /// 名前の下の小さな説明（機種名で呼んでいるときは番号、番号で呼んでいるときは方式だけ）。
    pub fn sub_name(&self, settings: &AppSettings) -> String {
        let mut parts = Vec::with_capacity(2);
        if self.name(settings) != self.info.label {
            parts.push(self.info.label.as_str());
        }
        parts.push(
            self.backend
                .as_ref()
                .map(|b| b.kind())
                .unwrap_or("明るさを変えられません"),
        );
        parts.join("・")
    }

    fn is_writing(&self) -> bool {
        self.brightness_writer.as_ref().is_some_and(|w| w.is_busy())
            || self.contrast_writer.as_ref().is_some_and(|w| w.is_busy())
    }

    /// 明るさを変えてモニターへ書く。値が変わらなければ何もしない。
    pub fn set_brightness(&mut self, percent: i32) -> bool {
        let percent = clamp(percent);
        let Some(writer) = &self.brightness_writer else {
            return false;
        };
        if percent == self.brightness {
            return false;
        }
        self.brightness = percent;
        self.edit_version += 1;
        writer.post(percent);
        true
    }

    pub fn set_contrast(&mut self, percent: i32) -> bool {
        let percent = clamp(percent);
        let Some(writer) = &self.contrast_writer else {
            return false;
        };
        if !self.has_contrast || percent == self.contrast {
            return false;
        }
        self.contrast = percent;
        self.edit_version += 1;
        writer.post(percent);
        true
    }

    /// 書き込み待ちの値を書き終えてから（長くても 1 秒）、モニターとの接続を閉じる。UI スレッドから呼ばない。
    fn close(self) {
        for writer in [&self.brightness_writer, &self.contrast_writer]
            .into_iter()
            .flatten()
        {
            writer.wait_idle(Duration::from_secs(1));
        }
    }
}

/// 画面下に一瞬出す通知の中身。
pub struct OsdMessage {
    pub glyph: char,
    pub text: String,
    pub value: Option<i32>,
}

#[derive(Default)]
pub struct Service {
    /// つながっているすべてのモニター（隠したものも含む）。
    pub all: Vec<Monitor>,
    /// 最初の検出が終わる前か、検出し直している最中。
    pub scanning: bool,
    generation: u32,
}

type Found = Vec<(DisplayInfo, Option<(Backend, i32, Option<i32>)>)>;

impl Service {
    pub fn new() -> Service {
        Service {
            scanning: true,
            ..Default::default()
        }
    }

    /// フライアウトに出すモニター（隠したものを除く）の番号。
    pub fn visible(&self, settings: &AppSettings) -> Vec<usize> {
        (0..self.all.len())
            .filter(|&i| !settings.is_hidden(self.all[i].id()))
            .collect()
    }

    fn targets(&self, settings: &AppSettings) -> Vec<usize> {
        self.visible(settings)
            .into_iter()
            .filter(|&i| self.all[i].is_supported())
            .collect()
    }

    /// 「すべてのモニター」のスライダーを出すか、出すならその値。
    pub fn all_slider(&self, settings: &AppSettings) -> Option<i32> {
        let targets = self.targets(settings);
        if !settings.general.show_all_monitors_slider || targets.len() < 2 {
            return None;
        }
        brightness::average(targets.iter().map(|&i| self.all[i].brightness))
    }

    /// モニターを探し直す。ケーブルの抜き差しや、モニターの電源を入れ直したときに使う。
    pub fn rescan(&mut self) {
        self.generation += 1;
        let generation = self.generation;
        self.scanning = true;
        // 探している間に変えられた値を、探し終わったあとに引き継ぐための目印
        let edit_versions: HashMap<String, u32> = self
            .all
            .iter()
            .map(|m| (m.id().to_ascii_uppercase(), m.edit_version))
            .collect();

        spawn(move || {
            let found: Found = display::get_all()
                .into_iter()
                .map(|info| {
                    let probe = Backend::probe(info.handle, info.is_internal);
                    if probe.is_none() {
                        log::info(&format!(
                            "{} ({}) は明るさを変えられません",
                            info.label, info.friendly_name
                        ));
                    }
                    (info, probe)
                })
                .collect();
            app::post(move |app: &mut App| {
                if app.service.finish_scan(generation, found, edit_versions) {
                    app.on_monitors_changed();
                }
            });
        });
    }

    fn finish_scan(
        &mut self,
        generation: u32,
        found: Found,
        edit_versions_at_start: HashMap<String, u32>,
    ) -> bool {
        if generation != self.generation {
            // もっと新しい検出が始まっている（found はここで閉じる）
            return false;
        }
        let old = std::mem::take(&mut self.all);
        for (info, probe) in found {
            let mut monitor = Monitor::new(info, probe);
            // 探している間に変えられていたら、変えたあとの値を引き継いで書き直す
            let key = monitor.id().to_ascii_uppercase();
            if let Some(previous) = old
                .iter()
                .find(|m| m.is_supported() && m.id().eq_ignore_ascii_case(monitor.id()))
                && monitor.is_supported()
                && edit_versions_at_start.get(&key) != Some(&previous.edit_version)
            {
                monitor.set_brightness(previous.brightness);
                if previous.has_contrast {
                    monitor.set_contrast(previous.contrast);
                }
            }
            if let Some(previous) = old
                .iter()
                .find(|m| m.id().eq_ignore_ascii_case(monitor.id()))
            {
                monitor.expanded = previous.expanded;
            }
            self.all.push(monitor);
        }
        // 古い接続は、書き込み待ちを書き終えてから裏で閉じる
        if !old.is_empty() {
            spawn(move || old.into_iter().for_each(Monitor::close));
        }
        self.scanning = false;
        let summary: Vec<String> = self
            .all
            .iter()
            .map(|m| {
                format!(
                    "{} {} [{}] {}%",
                    m.info.label,
                    m.info.friendly_name,
                    m.kind(),
                    m.brightness
                )
            })
            .collect();
        log::info(&format!("モニターを検出: {}", summary.join(", ")));
        true
    }

    /// モニターの今の明るさを読み直す（モニター本体のボタンや Windows の設定で変えられたときのため）。
    pub fn refresh_values(&self) {
        for monitor in self
            .all
            .iter()
            .filter(|m| m.is_supported() && !m.is_writing())
        {
            let Some(backend) = monitor.backend.clone() else {
                continue;
            };
            let generation = self.generation;
            let edit_version = monitor.edit_version;
            let id = monitor.id().to_string();
            let label = monitor.info.label.clone();
            spawn(move || {
                let brightness = backend.read_brightness();
                let contrast = backend.read_contrast();
                if brightness.is_none() {
                    log::error(&format!("{label} の明るさの読み取りに失敗"));
                    return;
                }
                app::post(move |app: &mut App| {
                    if app.service.generation != generation {
                        return;
                    }
                    let Some(m) = app.service.all.iter_mut().find(|m| m.id() == id) else {
                        return;
                    };
                    // 読んでいる間に変えられていたら、読んだ値は古いので使わない
                    if m.edit_version != edit_version || m.is_writing() {
                        return;
                    }
                    if let Some(b) = brightness {
                        m.brightness = b;
                    }
                    if let Some(c) = contrast.filter(|_| m.has_contrast) {
                        m.contrast = c;
                    }
                    app.on_brightness_changed();
                });
            });
        }
    }

    /// ホイール・ホットキー用。設定に合わせて、すべてのモニターかマウスのあるモニターを 1 段変える。
    pub fn adjust(
        &mut self,
        settings: &AppSettings,
        direction: i32,
        cursor: (i32, i32),
    ) -> OsdMessage {
        let mut targets = self.targets(settings);
        if settings.general.adjust_target == AdjustTarget::UnderCursor {
            let under: Vec<usize> = targets
                .iter()
                .copied()
                .filter(|&i| {
                    let b = self.all[i].info.bounds;
                    cursor.0 >= b.left
                        && cursor.0 < b.right
                        && cursor.1 >= b.top
                        && cursor.1 < b.bottom
                })
                .collect();
            if !under.is_empty() {
                targets = under;
            }
        }
        if targets.is_empty() {
            return OsdMessage {
                glyph: crate::ui::glyph::WARNING,
                text: "明るさを変えられるモニターがありません".into(),
                value: None,
            };
        }
        let step = settings.general.step_percent;
        for &i in &targets {
            let current = self.all[i].brightness;
            self.all[i].set_brightness(brightness::step(current, step, direction));
        }
        let text = if targets.len() == 1 {
            self.all[targets[0]].name(settings).to_string()
        } else {
            "明るさ".into()
        };
        let value =
            brightness::average(targets.iter().map(|&i| self.all[i].brightness)).unwrap_or(0);
        OsdMessage {
            glyph: crate::ui::glyph::BRIGHTNESS,
            text,
            value: Some(value),
        }
    }

    /// 明るさを変えられるすべてのモニター（隠したものを除く）を同じ明るさにする。
    pub fn set_all(&mut self, settings: &AppSettings, percent: i32) {
        for i in self.targets(settings) {
            self.all[i].set_brightness(percent);
        }
    }

    /// プリセットを当てる。隠したモニターは変えない（ホイール・ホットキーと同じ）。
    pub fn apply_preset(&mut self, settings: &AppSettings, preset: &Preset) {
        let targets = self.targets(settings);
        let plan = preset.plan(targets.iter().map(|&i| self.all[i].id()));
        for (id, percent) in plan {
            if let Some(&i) = targets
                .iter()
                .find(|&&i| self.all[i].id().eq_ignore_ascii_case(&id))
            {
                self.all[i].set_brightness(percent);
            }
        }
    }

    /// 今の明るさ（プリセットの保存用）。隠したモニターは含めない。
    pub fn capture(&self, settings: &AppSettings) -> Vec<(String, i32)> {
        self.targets(settings)
            .into_iter()
            .map(|i| (self.all[i].id().to_string(), self.all[i].brightness))
            .collect()
    }

    pub fn has_supported(&self, settings: &AppSettings) -> bool {
        !self.targets(settings).is_empty()
    }

    /// トレイアイコンの説明文。
    pub fn tooltip(&self, settings: &AppSettings) -> String {
        let supported: Vec<&Monitor> = self.all.iter().filter(|m| m.is_supported()).collect();
        if supported.is_empty() {
            return if self.scanning {
                "LuxDeck: モニターを探しています".into()
            } else {
                "LuxDeck: 明るさを変えられるモニターがありません".into()
            };
        }
        let mut text = String::from("LuxDeck");
        for m in supported {
            text.push_str(&format!("\n{}: {}%", m.name(settings), m.brightness));
        }
        text
    }

    /// 終了時。書き込み待ちを書き終えてから閉じる。
    pub fn shutdown(&mut self) {
        std::mem::take(&mut self.all)
            .into_iter()
            .for_each(Monitor::close);
    }
}
