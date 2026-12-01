using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using BrightDeck.App.Win32;

namespace BrightDeck.App.Services.Brightness;

/// <summary>つながっているモニター 1 台。</summary>
/// <param name="Handle">HMONITOR。</param>
/// <param name="GdiName">\\.\DISPLAY1 のような名前（接続のしかたで変わる）。</param>
/// <param name="Id">設定に保存する ID。モニターの機器パスで、同じ端子につなぐ限り変わらない。</param>
/// <param name="Label">「ディスプレイ 1 (メイン)」のような、番号と向きの名前。</param>
/// <param name="FriendlyName">モニターが名乗る機種名（例: DELL U2720Q）。取れなければ空。</param>
internal sealed record DisplayInfo(
    IntPtr Handle,
    string GdiName,
    string Id,
    Rect Bounds,
    bool IsPrimary,
    string Label,
    string FriendlyName,
    bool IsInternal);

/// <summary>モニターの一覧を作る。名前と内蔵画面かどうかは DisplayConfig から取る。</summary>
internal static partial class DisplayEnumerator
{
    private const int ErrorInsufficientBuffer = 122;

    public static List<DisplayInfo> GetAll()
    {
        var targets = GetTargetNames();
        var raw = new List<(IntPtr Handle, string Device, Rect Bounds, bool IsPrimary)>();
        DisplayNativeMethods.EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (monitor, _, _, _) =>
        {
            var info = new MonitorInfoEx { Size = (uint)Marshal.SizeOf<MonitorInfoEx>(), Device = "" };
            if (DisplayNativeMethods.GetMonitorInfoEx(monitor, ref info))
            {
                raw.Add((monitor, info.Device, info.Monitor, (info.Flags & DisplayNativeMethods.MonitorInfoPrimary) != 0));
            }

            return true;
        }, IntPtr.Zero);

        var primary = raw.FirstOrDefault(m => m.IsPrimary);
        return raw
            .OrderBy(m => DisplayNumber(m.Device))
            .Select(m =>
            {
                targets.TryGetValue(m.Device, out var target);
                var id = string.IsNullOrEmpty(target.Path) ? m.Device : target.Path;
                return new DisplayInfo(
                    m.Handle,
                    m.Device,
                    id,
                    m.Bounds,
                    m.IsPrimary,
                    MakeLabel(m.Device, m.Bounds, m.IsPrimary, primary.Bounds),
                    target.FriendlyName ?? "",
                    target.IsInternal);
            })
            .ToList();
    }

    /// <summary>GDI の名前（\\.\DISPLAY1）ごとの、モニターの機種名・機器パス・内蔵かどうか。</summary>
    private static Dictionary<string, (string? FriendlyName, string? Path, bool IsInternal)> GetTargetNames()
    {
        var result = new Dictionary<string, (string?, string?, bool)>(StringComparer.OrdinalIgnoreCase);
        try
        {
            // 表示の切り替え直後は、大きさを聞いてから中身を取るまでの間に構成が変わって失敗することがあるので、数回やり直す
            // （失敗したままだと ID が \\.\DISPLAY1 などになり、付けた名前や隠す設定が外れる）
            DisplayConfigPathInfo[] paths = [];
            uint pathCount = 0;
            for (var attempt = 0; ; attempt++)
            {
                if (DisplayNativeMethods.GetDisplayConfigBufferSizes(DisplayNativeMethods.QdcOnlyActivePaths, out pathCount, out var modeCount) != 0)
                {
                    return result;
                }

                paths = new DisplayConfigPathInfo[pathCount];
                var modes = new DisplayConfigModeInfo[modeCount];
                var status = DisplayNativeMethods.QueryDisplayConfig(DisplayNativeMethods.QdcOnlyActivePaths, ref pathCount, paths, ref modeCount, modes, IntPtr.Zero);
                if (status == 0)
                {
                    break;
                }

                if (status != ErrorInsufficientBuffer || attempt >= 4)
                {
                    Log.Error($"モニターの構成の取得に失敗 (エラー {status})");
                    return result;
                }

                Thread.Sleep(100);
            }

            foreach (var path in paths.AsSpan(0, (int)pathCount))
            {
                var source = new DisplayConfigSourceDeviceName
                {
                    Header = new DisplayConfigDeviceInfoHeader
                    {
                        Type = DisplayNativeMethods.DeviceInfoGetSourceName,
                        Size = (uint)Marshal.SizeOf<DisplayConfigSourceDeviceName>(),
                        AdapterId = path.SourceInfo.AdapterId,
                        Id = path.SourceInfo.Id,
                    },
                    ViewGdiDeviceName = "",
                };
                var target = new DisplayConfigTargetDeviceName
                {
                    Header = new DisplayConfigDeviceInfoHeader
                    {
                        Type = DisplayNativeMethods.DeviceInfoGetTargetName,
                        Size = (uint)Marshal.SizeOf<DisplayConfigTargetDeviceName>(),
                        AdapterId = path.TargetInfo.AdapterId,
                        Id = path.TargetInfo.Id,
                    },
                    MonitorFriendlyDeviceName = "",
                    MonitorDevicePath = "",
                };

                if (DisplayNativeMethods.DisplayConfigGetSourceName(ref source) != 0
                    || DisplayNativeMethods.DisplayConfigGetTargetName(ref target) != 0)
                {
                    continue;
                }

                // 複製表示で 1 つの画面に複数のモニターがあるときは、最初の 1 台を代表にする
                result.TryAdd(source.ViewGdiDeviceName, (
                    target.MonitorFriendlyDeviceName,
                    target.MonitorDevicePath,
                    DisplayNativeMethods.IsInternal(target.OutputTechnology)));
            }
        }
        catch (Exception ex) when (ex is EntryPointNotFoundException or DllNotFoundException)
        {
            Log.Error("モニター名の取得に失敗", ex);
        }

        return result;
    }

    private static int DisplayNumber(string device) =>
        DigitsRegex().Match(device) is { Success: true } match && int.TryParse(match.Value, out var number) ? number : int.MaxValue;

    /// <summary>「ディスプレイ 1 (上)」のように、番号とメインモニターから見た向きで呼ぶ。</summary>
    private static string MakeLabel(string device, Rect bounds, bool isPrimary, Rect primary)
    {
        var number = DisplayNumber(device);
        var name = number == int.MaxValue ? device : $"ディスプレイ {number}";
        if (isPrimary)
        {
            return $"{name} (メイン)";
        }

        var dx = (bounds.Left + bounds.Right - primary.Left - primary.Right) / 2;
        var dy = (bounds.Top + bounds.Bottom - primary.Top - primary.Bottom) / 2;
        var direction = Math.Abs(dy) >= Math.Abs(dx)
            ? (dy < 0 ? "上" : "下")
            : (dx < 0 ? "左" : "右");
        return $"{name} ({direction})";
    }

    [GeneratedRegex(@"\d+$")]
    private static partial Regex DigitsRegex();
}
