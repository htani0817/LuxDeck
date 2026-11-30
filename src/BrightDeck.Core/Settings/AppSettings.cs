using BrightDeck.Core.Brightness;
using BrightDeck.Core.Hotkeys;

namespace BrightDeck.Core.Settings;

/// <summary>settings.json に保存する設定全体。</summary>
public sealed class AppSettings
{
    public int SchemaVersion { get; set; } = 1;

    /// <summary>初回起動の案内を出したか。</summary>
    public bool WelcomeShown { get; set; }

    public GeneralSettings General { get; set; } = new();

    public List<HotkeyBinding> Hotkeys { get; set; } = HotkeyBinding.CreateDefaults();

    /// <summary>キーはモニターの ID（接続先ごとに変わらない名前）。表示名の変更や非表示の指定を持つ。</summary>
    public Dictionary<string, MonitorCustomization> Monitors { get; set; } = [];

    public List<BrightnessPreset> Presets { get; set; } = [];

    /// <summary>JSON から読んだ直後に null や範囲外の値を既定値へ戻す。</summary>
    public void Normalize()
    {
        General ??= new();
        Hotkeys ??= [];
        Monitors ??= [];
        Presets ??= [];
        foreach (var preset in Presets)
        {
            preset.Name ??= "";
            preset.Monitors ??= [];
            foreach (var key in preset.Monitors.Keys.ToList())
            {
                preset.Monitors[key] = BrightnessMath.Clamp(preset.Monitors[key]);
            }
        }

        General.StepPercent = Math.Clamp(General.StepPercent, 1, 25);
        if (!Enum.IsDefined(General.Theme))
        {
            General.Theme = AppTheme.System;
        }

        if (!Enum.IsDefined(General.AdjustTarget))
        {
            General.AdjustTarget = AdjustTarget.All;
        }
    }
}

/// <summary>画面の配色。</summary>
public enum AppTheme
{
    /// <summary>Windows の設定（アプリ モード）に合わせる。</summary>
    System,

    /// <summary>白い背景。</summary>
    Light,

    /// <summary>黒い背景。</summary>
    Dark,
}

/// <summary>トレイアイコンのホイールとホットキーで、どのモニターの明るさを変えるか。</summary>
public enum AdjustTarget
{
    /// <summary>明るさを変えられるすべてのモニター。</summary>
    All,

    /// <summary>マウスポインターがあるモニターだけ。</summary>
    UnderCursor,
}

public sealed class GeneralSettings
{
    public AppTheme Theme { get; set; } = AppTheme.System;

    public bool LaunchAtStartup { get; set; }

    /// <summary>ホットキー操作時に画面下へ OSD を出す。</summary>
    public bool ShowOsd { get; set; } = true;

    /// <summary>ホイール 1 段・ホットキー 1 回で変わる明るさ（%）。</summary>
    public int StepPercent { get; set; } = 5;

    /// <summary>モニターが 2 台以上のとき、まとめて動かすスライダーを出す。</summary>
    public bool ShowAllMonitorsSlider { get; set; } = true;

    public AdjustTarget AdjustTarget { get; set; } = AdjustTarget.All;
}

public sealed class MonitorCustomization
{
    public string? DisplayName { get; set; }

    public bool Hidden { get; set; }
}
