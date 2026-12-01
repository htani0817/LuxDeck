//! 明るさの値（0〜100%）の計算と、プリセット。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub fn clamp(percent: i32) -> i32 {
    percent.clamp(0, 100)
}

/// モニターの値（0〜max）を 0〜100% にする。最大値が 0 なら 0。
pub fn to_percent(raw: u32, max: u32) -> i32 {
    if max == 0 {
        return 0;
    }
    clamp(round_half_even(raw.min(max) as f64 * 100.0 / max as f64) as i32)
}

/// 0〜100% をモニターの値（0〜max）にする。
pub fn from_percent(percent: i32, max: u32) -> u32 {
    round_half_even(clamp(percent) as f64 * max as f64 / 100.0) as u32
}

/// ホイールやホットキーで段階的に変える。今の値が刻みの途中（例: 刻み 5 で 43%）なら、
/// まず刻みの倍数（上げるなら 45%、下げるなら 40%）にそろえる。
pub fn step(current: i32, step: i32, direction: i32) -> i32 {
    let current = clamp(current);
    if step <= 0 || direction == 0 {
        return current;
    }
    let remainder = current % step;
    let next = if direction > 0 {
        current - remainder + step
    } else if remainder == 0 {
        current - step
    } else {
        current - remainder
    };
    clamp(next)
}

/// まとめて動かすスライダーに出す値（平均）。対象が無ければ None。
pub fn average(values: impl IntoIterator<Item = i32>) -> Option<i32> {
    let (sum, count) = values
        .into_iter()
        .fold((0i64, 0i64), |(s, c), v| (s + v as i64, c + 1));
    if count == 0 {
        None
    } else {
        // C# の Math.Round（偶数丸め）に合わせる
        Some(round_half_even(sum as f64 / count as f64) as i32)
    }
}

pub fn round_half_even(value: f64) -> f64 {
    let rounded = value.round();
    if (value - value.trunc()).abs() == 0.5 && rounded % 2.0 != 0.0 {
        rounded - value.signum()
    } else {
        rounded
    }
}

/// モニターごとの明るさに名前を付けて保存したもの（「昼」「夜」「映画」など）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Preset {
    pub id: String,
    pub name: String,
    /// キーはモニターの ID、値は明るさ（0〜100%）。
    pub monitors: BTreeMap<String, i32>,
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            id: super::new_id(),
            name: String::new(),
            monitors: BTreeMap::new(),
        }
    }
}

impl Preset {
    /// 今の明るさからプリセットを作る。
    pub fn capture(name: &str, current: impl IntoIterator<Item = (String, i32)>) -> Self {
        let mut preset = Preset {
            name: name.to_string(),
            ..Default::default()
        };
        for (id, percent) in current {
            preset.monitors.insert(id, clamp(percent));
        }
        preset
    }

    /// 今つながっているモニターのうち、このプリセットに値があるものと、その明るさ。
    /// 保存したときに無かったモニターは変えない。ID は大文字小文字を区別しない。
    pub fn plan<'a>(&self, connected: impl IntoIterator<Item = &'a str>) -> Vec<(String, i32)> {
        connected
            .into_iter()
            .filter_map(|id| {
                self.monitors
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(id))
                    .map(|(_, value)| (id.to_string(), clamp(*value)))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 生の値と百分率を行き来できる() {
        assert_eq!(to_percent(50, 100), 50);
        assert_eq!(to_percent(32, 64), 50);
        assert_eq!(to_percent(200, 100), 100);
        assert_eq!(to_percent(10, 0), 0);
        assert_eq!(from_percent(50, 64), 32);
        assert_eq!(from_percent(150, 100), 100);
        assert_eq!(from_percent(-5, 100), 0);
    }

    #[test]
    fn 刻みの途中ならまず刻みにそろえる() {
        assert_eq!(step(43, 5, 1), 45);
        assert_eq!(step(43, 5, -1), 40);
        assert_eq!(step(45, 5, 1), 50);
        assert_eq!(step(45, 5, -1), 40);
        assert_eq!(step(98, 5, 1), 100);
        assert_eq!(step(2, 5, -1), 0);
        assert_eq!(step(0, 5, -1), 0);
        assert_eq!(step(50, 0, 1), 50);
    }

    #[test]
    fn 平均は対象が無ければなし() {
        assert_eq!(average([]), None);
        assert_eq!(average([40, 60]), Some(50));
        assert_eq!(average([40, 41]), Some(40));
        assert_eq!(average([41, 42]), Some(42));
    }

    #[test]
    fn プリセットは保存時に無かったモニターを変えない() {
        let preset = Preset::capture("夜", [("A".to_string(), 30), ("B".to_string(), 140)]);
        assert_eq!(preset.monitors["B"], 100);
        let plan = preset.plan(["a", "C"]);
        assert_eq!(plan, vec![("a".to_string(), 30)]);
    }
}
