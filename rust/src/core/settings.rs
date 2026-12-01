//! settings.json に保存する設定。C# 版（1.x）と同じ形なので、そのまま読み書きできる。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::brightness::{Preset, clamp};
use super::hotkey::HotkeyBinding;
use super::lenient_enum;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AppTheme {
    /// Windows の設定（アプリ モード）に合わせる。
    #[default]
    System,
    Light,
    Dark,
}

/// トレイアイコンのホイールとホットキーで、どのモニターの明るさを変えるか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AdjustTarget {
    #[default]
    All,
    UnderCursor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralSettings {
    #[serde(deserialize_with = "lenient_enum")]
    pub theme: AppTheme,
    pub launch_at_startup: bool,
    /// ホットキー操作時に画面下へ OSD を出す。
    pub show_osd: bool,
    /// ホイール 1 段・ホットキー 1 回で変わる明るさ（%）。
    pub step_percent: i32,
    /// モニターが 2 台以上のとき、まとめて動かすスライダーを出す。
    pub show_all_monitors_slider: bool,
    #[serde(deserialize_with = "lenient_enum")]
    pub adjust_target: AdjustTarget,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            theme: AppTheme::System,
            launch_at_startup: false,
            show_osd: true,
            step_percent: 5,
            show_all_monitors_slider: true,
            adjust_target: AdjustTarget::All,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MonitorCustomization {
    pub display_name: Option<String>,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub schema_version: i32,
    /// 初回起動の案内を出したか。
    pub welcome_shown: bool,
    pub general: GeneralSettings,
    pub hotkeys: Vec<HotkeyBinding>,
    /// キーはモニターの ID。表示名の変更や非表示の指定を持つ。
    pub monitors: BTreeMap<String, MonitorCustomization>,
    pub presets: Vec<Preset>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            welcome_shown: false,
            general: GeneralSettings::default(),
            hotkeys: HotkeyBinding::defaults(),
            monitors: BTreeMap::new(),
            presets: Vec::new(),
        }
    }
}

impl AppSettings {
    /// 読んだ直後に範囲外の値を直す。
    pub fn normalize(&mut self) {
        self.general.step_percent = self.general.step_percent.clamp(1, 25);
        for preset in &mut self.presets {
            for value in preset.monitors.values_mut() {
                *value = clamp(*value);
            }
        }
    }

    /// モニター ID の設定（大文字小文字を区別しない）。
    pub fn customization(&self, id: &str) -> Option<&MonitorCustomization> {
        self.monitors
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(id))
            .map(|(_, v)| v)
    }

    pub fn customization_mut(&mut self, id: &str) -> &mut MonitorCustomization {
        let key = self
            .monitors
            .keys()
            .find(|k| k.eq_ignore_ascii_case(id))
            .cloned()
            .unwrap_or_else(|| id.to_string());
        self.monitors.entry(key).or_default()
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.customization(id).is_some_and(|c| c.hidden)
    }

    pub fn display_name(&self, id: &str) -> Option<&str> {
        self.customization(id)
            .and_then(|c| c.display_name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

/// 設定を JSON ファイルへ読み書きする。壊れたファイルは退避して既定値で起動する。
pub struct SettingsStore {
    pub path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// 戻り値の 2 つめは、壊れていて退避したファイルの場所。
    pub fn load(&self) -> (AppSettings, Option<PathBuf>) {
        let Ok(bytes) = std::fs::read(&self.path) else {
            return (AppSettings::default(), None);
        };
        // BOM 付きでも読めるようにする
        let text = String::from_utf8_lossy(&bytes);
        let text = text.trim_start_matches('\u{feff}');
        match serde_json::from_str::<AppSettings>(text) {
            Ok(mut settings) => {
                settings.normalize();
                (settings, None)
            }
            Err(_) => {
                // 手で壊した設定でも起動できるよう、元ファイルを残して既定値に戻す
                let backup = broken_path(&self.path);
                let _ = std::fs::rename(&self.path, &backup);
                (AppSettings::default(), Some(backup))
            }
        }
    }

    pub fn save(&self, settings: &AppSettings) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
        // 書き込み途中で落ちても元の設定が消えないよう、一時ファイル経由で置き換える
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, json)?;
        std::fs::rename(&temp, &self.path)
    }
}

fn broken_path(path: &Path) -> PathBuf {
    let stamp = super::local_timestamp_compact();
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".broken-{stamp}"));
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::hotkey::{HotkeyAction, Modifiers};

    const CSHARP_JSON: &str = r#"{
  "schemaVersion": 1,
  "welcomeShown": true,
  "general": {
    "theme": "Dark",
    "launchAtStartup": false,
    "showOsd": true,
    "stepPercent": 50,
    "showAllMonitorsSlider": true,
    "adjustTarget": "UnderCursor"
  },
  "hotkeys": [
    {
      "id": "db13bf18-e4f0-49e7-a005-408d63ed6385",
      "action": "ApplyPreset",
      "presetId": "0f0e2f6a-1111-2222-3333-444455556666",
      "modifiers": "Alt, Control",
      "virtualKey": 66,
      "enabled": true
    }
  ],
  "monitors": { "\\\\?\\DISPLAY#ABC": { "displayName": "上", "hidden": true } },
  "presets": [ { "id": "0f0e2f6a-1111-2222-3333-444455556666", "name": "夜", "monitors": { "\\\\?\\DISPLAY#ABC": 130 } } ]
}"#;

    #[test]
    fn csharp版の設定を読める() {
        let mut s: AppSettings = serde_json::from_str(CSHARP_JSON).unwrap();
        s.normalize();
        assert_eq!(s.general.theme, AppTheme::Dark);
        assert_eq!(s.general.adjust_target, AdjustTarget::UnderCursor);
        assert_eq!(s.general.step_percent, 25);
        assert_eq!(s.hotkeys[0].action, HotkeyAction::ApplyPreset);
        assert_eq!(s.hotkeys[0].modifiers, Modifiers::ALT | Modifiers::CONTROL);
        assert_eq!(s.hotkeys[0].virtual_key, 66);
        assert!(s.is_hidden("\\\\?\\display#abc"));
        assert_eq!(s.display_name("\\\\?\\DISPLAY#ABC"), Some("上"));
        assert_eq!(s.presets[0].monitors.values().next(), Some(&100));
    }

    #[test]
    fn 書いた設定を読み直すと同じになる() {
        let mut s = AppSettings::default();
        s.presets
            .push(Preset::capture("昼", [("X".to_string(), 70)]));
        let json = serde_json::to_string_pretty(&s).unwrap();
        assert!(json.contains("\"modifiers\": \"Alt, Control\""));
        assert!(json.contains("\"theme\": \"System\""));
        let back: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn 知らない値と欠けた項目は既定値にする() {
        let s: AppSettings =
            serde_json::from_str(r#"{"general":{"theme":"Purple","adjustTarget":3}}"#).unwrap();
        assert_eq!(s.general.theme, AppTheme::System);
        assert_eq!(s.general.adjust_target, AdjustTarget::All);
        assert!(s.general.show_osd);
        assert_eq!(s.hotkeys.len(), 3);
    }

    #[test]
    fn 壊れた設定は退避して既定値で起動する() {
        let dir = std::env::temp_dir().join(format!("luxdeck-test-{}", crate::core::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ broken").unwrap();
        let store = SettingsStore::new(path.clone());
        let (settings, backup) = store.load();
        assert_eq!(
            settings,
            AppSettings {
                hotkeys: settings.hotkeys.clone(),
                ..AppSettings::default()
            }
        );
        assert!(backup.unwrap().exists());
        assert!(!path.exists());
        store.save(&settings).unwrap();
        assert_eq!(store.load().0, settings);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
