//! Segoe Fluent Icons の文字コード（C# 版の Glyphs と同じ）。

pub const BRIGHTNESS: char = '\u{E706}';
pub const CONTRAST: char = '\u{E7A1}';
pub const MONITOR: char = '\u{E7F4}';
pub const LAPTOP: char = '\u{E7F8}';
pub const MONITORS: char = '\u{E7C4}';
pub const SETTINGS: char = '\u{E713}';
pub const MORE: char = '\u{E712}';
pub const INFO: char = '\u{E946}';
pub const DELETE: char = '\u{E74D}';
pub const ADD: char = '\u{E710}';
pub const REMOVE: char = '\u{E738}';
pub const KEYBOARD: char = '\u{E765}';
pub const REFRESH: char = '\u{E72C}';
pub const PRESETS: char = '\u{E8F1}';
pub const OPEN_EXTERNAL: char = '\u{E8A7}';
pub const WARNING: char = '\u{E7BA}';
pub const CHEVRON_DOWN: char = '\u{E70D}';
pub const CHEVRON_UP: char = '\u{E70E}';
pub const THEME: char = '\u{E790}';
pub const POWER: char = '\u{E7E8}';
pub const STEP: char = '\u{E962}';
pub const FOLDER: char = '\u{E8B7}';

pub fn for_monitor(is_internal: bool) -> char {
    if is_internal { LAPTOP } else { MONITOR }
}
