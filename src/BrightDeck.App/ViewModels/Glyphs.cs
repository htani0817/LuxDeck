using Microsoft.UI.Xaml;

namespace BrightDeck.App.ViewModels;

/// <summary>Segoe Fluent Icons の文字コード。</summary>
internal static class Glyphs
{
    public const string Brightness = "";
    public const string Contrast = "";
    public const string Monitor = "";
    public const string Laptop = "";
    public const string Monitors = "";
    public const string Settings = "";
    public const string More = "";
    public const string Check = "";
    public const string Info = "";
    public const string Delete = "";
    public const string Add = "";
    public const string Edit = "";
    public const string Hide = "";
    public const string Keyboard = "";
    public const string Sliders = "";
    public const string Refresh = "";
    public const string Presets = "";
    public const string OpenExternal = "";
    public const string Warning = "";
    public const string ChevronDown = "";
    public const string ChevronUp = "";

    public static string ForMonitor(bool isInternal) => isInternal ? Laptop : Monitor;
}

/// <summary>x:Bind の関数バインドで使う小さな変換。</summary>
internal static class Bind
{
    public static Visibility Visible(bool value) => value ? Visibility.Visible : Visibility.Collapsed;

    public static Visibility Collapsed(bool value) => value ? Visibility.Collapsed : Visibility.Visible;

    public static string Percent(double value) => ((int)Math.Round(value)).ToString();

    public static double Opacity(bool dimmed) => dimmed ? 0.45 : 1.0;
}
