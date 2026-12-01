using System.Collections.ObjectModel;
using BrightDeck.App.Services.Brightness;
using BrightDeck.App.ViewModels;
using BrightDeck.App.Win32;
using BrightDeck.Core.Brightness;
using BrightDeck.Core.Settings;
using Microsoft.UI.Dispatching;

namespace BrightDeck.App.Services;

/// <summary>画面下に一瞬出す通知の中身。</summary>
internal sealed record OsdMessage(string Glyph, string Text, double? Value = null);

/// <summary>
/// モニターの一覧と明るさを持つ。モニターとのやり取り（DDC/CI・WMI）は遅いので裏のスレッドで行い、
/// 結果だけを UI スレッドで反映する。
/// </summary>
internal sealed class BrightnessService : IDisposable
{
    private readonly DispatcherQueue _dispatcher;
    private readonly SettingsService _settings;
    private readonly List<MonitorViewModel> _all = [];
    private int _scanGeneration;
    private bool _disposed;

    public BrightnessService(DispatcherQueue dispatcher, SettingsService settings)
    {
        _dispatcher = dispatcher;
        _settings = settings;
        AllMonitors.Edited += (_, percent) => SetAll(percent);
    }

    /// <summary>フライアウトに出すモニター（隠したものを除く）。</summary>
    public ObservableCollection<MonitorViewModel> Monitors { get; } = [];

    public AllMonitorsViewModel AllMonitors { get; } = new();

    /// <summary>つながっているすべてのモニター（隠したものも含む。設定画面用）。</summary>
    public IReadOnlyList<MonitorViewModel> AllConnected => _all;

    /// <summary>最初の検出が終わる前か、検出し直している最中。</summary>
    public bool IsScanning { get; private set; } = true;

    /// <summary>モニターの検出が終わった・一覧が変わった。</summary>
    public event EventHandler? MonitorsChanged;

    /// <summary>モニターを探し終わった（設定画面のモニター一覧を作り直す）。</summary>
    public event EventHandler? ScanCompleted;

    /// <summary>どれかのモニターの明るさが変わった（トレイアイコンの説明文を合わせる）。</summary>
    public event EventHandler? BrightnessChanged;

    public event EventHandler<OsdMessage>? OsdRequested;

    /// <summary>モニターを探し直す。ケーブルの抜き差しや、モニターの電源を入れ直したときに使う。</summary>
    public void Rescan()
    {
        var generation = ++_scanGeneration;
        IsScanning = true;
        MonitorsChanged?.Invoke(this, EventArgs.Empty);

        // 探している間に変えられた値を、探し終わったあとに引き継ぐための目印
        var editVersions = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        foreach (var monitor in _all)
        {
            editVersions.TryAdd(monitor.Id, monitor.EditVersion);
        }

        _ = Task.Run(() =>
        {
            var found = new List<(DisplayInfo Info, IBrightnessBackend? Backend, int Brightness, int? Contrast)>();
            try
            {
                foreach (var info in DisplayEnumerator.GetAll())
                {
                    found.Add(Probe(info));
                }
            }
            catch (Exception ex)
            {
                Log.Error("モニターの検出に失敗", ex);
            }

            _dispatcher.TryEnqueue(() =>
            {
                if (_disposed || generation != _scanGeneration)
                {
                    // もっと新しい検出が始まっている
                    foreach (var item in found)
                    {
                        item.Backend?.Dispose();
                    }

                    return;
                }

                ReplaceMonitors(found, editVersions);
            });
        });
    }

    /// <summary>モニターの今の明るさを読み直す（モニター本体のボタンや Windows の設定で変えられたときのため）。</summary>
    public void RefreshValues()
    {
        foreach (var monitor in _all.Where(m => m.IsSupported).ToList())
        {
            if (monitor.IsWriting || monitor.Backend is not { } backend)
            {
                continue;
            }

            var generation = _scanGeneration;
            var editVersion = monitor.EditVersion;
            _ = Task.Run(() =>
            {
                int? brightness;
                int? contrast;
                try
                {
                    brightness = backend.ReadBrightness();
                    contrast = backend.SupportsContrast ? backend.ReadContrast() : null;
                }
                catch (Exception ex)
                {
                    Log.Error($"{monitor.Info.Label} の明るさの読み取りに失敗", ex);
                    return;
                }

                _dispatcher.TryEnqueue(() =>
                {
                    // 読んでいる間に変えられていたら、読んだ値は古いので使わない
                    if (generation == _scanGeneration && editVersion == monitor.EditVersion && !monitor.IsWriting)
                    {
                        monitor.SyncFromSystem(brightness, contrast);
                        UpdateAllSlider();
                        BrightnessChanged?.Invoke(this, EventArgs.Empty);
                    }
                });
            });
        }
    }

    /// <summary>設定（名前・非表示・まとめて動かすスライダー）を一覧に反映する。</summary>
    public void ApplySettings()
    {
        foreach (var monitor in _all)
        {
            monitor.ApplyName(GetCustomization(monitor.Id)?.DisplayName);
        }

        var visible = _all.Where(m => GetCustomization(m.Id)?.Hidden != true).ToList();
        if (!visible.SequenceEqual(Monitors))
        {
            Monitors.Clear();
            foreach (var monitor in visible)
            {
                Monitors.Add(monitor);
            }
        }

        UpdateAllSlider();
        MonitorsChanged?.Invoke(this, EventArgs.Empty);
    }

    public MonitorCustomization? GetCustomization(string id) =>
        _settings.Current.Monitors.FirstOrDefault(p => string.Equals(p.Key, id, StringComparison.OrdinalIgnoreCase)).Value;

    public MonitorCustomization GetOrCreateCustomization(string id)
    {
        if (GetCustomization(id) is { } existing)
        {
            return existing;
        }

        var created = new MonitorCustomization();
        _settings.Current.Monitors[id] = created;
        return created;
    }

    /// <summary>ホイール・ホットキー用。設定に合わせて、すべてのモニターかマウスのあるモニターを 1 段変える。</summary>
    public void Adjust(int direction, bool showOsd)
    {
        var targets = GetAdjustTargets();
        if (targets.Count == 0)
        {
            if (showOsd)
            {
                OsdRequested?.Invoke(this, new OsdMessage(Glyphs.Warning, "明るさを変えられるモニターがありません"));
            }

            return;
        }

        var step = _settings.Current.General.StepPercent;
        foreach (var monitor in targets)
        {
            monitor.SetBrightness(BrightnessMath.Step(monitor.Percent, step, direction));
        }

        if (showOsd)
        {
            var label = targets.Count == 1 ? targets[0].Name : "明るさ";
            var value = BrightnessMath.Average(targets.Select(m => m.Percent)) ?? 0;
            OsdRequested?.Invoke(this, new OsdMessage(Glyphs.Brightness, label, value));
        }
    }

    /// <summary>明るさを変えられるすべてのモニターを同じ明るさにする。</summary>
    public void SetAll(int percent)
    {
        foreach (var monitor in Monitors.Where(m => m.IsSupported))
        {
            monitor.SetBrightness(percent);
        }
    }

    /// <summary>プリセットを当てる。隠したモニターは変えない（ホイール・ホットキーと同じ）。</summary>
    public void ApplyPreset(BrightnessPreset preset, bool showOsd)
    {
        var targets = Monitors.Where(m => m.IsSupported).ToList();
        foreach (var (id, percent) in preset.Plan(targets.Select(m => m.Id)))
        {
            targets.First(m => string.Equals(m.Id, id, StringComparison.OrdinalIgnoreCase)).SetBrightness(percent);
        }

        if (showOsd)
        {
            OsdRequested?.Invoke(this, new OsdMessage(Glyphs.Presets, $"プリセット: {preset.Name}"));
        }
    }

    /// <summary>今の明るさ（プリセットの保存用）。隠したモニターは含めない。</summary>
    public IEnumerable<(string MonitorId, int Percent)> Capture() =>
        Monitors.Where(m => m.IsSupported).Select(m => (m.Id, m.Percent));

    public void Dispose()
    {
        _disposed = true;
        foreach (var monitor in _all)
        {
            monitor.Dispose();
        }

        _all.Clear();
    }

    private static (DisplayInfo, IBrightnessBackend?, int, int?) Probe(DisplayInfo info)
    {
        try
        {
            // 内蔵画面は WMI、外付けは DDC/CI。内蔵でも WMI が使えなければ DDC/CI を試す
            if (info.IsInternal && WmiBackend.TryCreate(out var wmiBrightness) is { } wmi)
            {
                return (info, wmi, wmiBrightness, null);
            }

            if (DdcBackend.TryCreate(info.Handle, out var brightness, out var contrast) is { } ddc)
            {
                return (info, ddc, brightness, contrast);
            }
        }
        catch (Exception ex)
        {
            Log.Error($"{info.Label} の確認に失敗", ex);
        }

        Log.Info($"{info.Label} ({info.FriendlyName}) は明るさを変えられません");
        return (info, null, 0, null);
    }

    private void ReplaceMonitors(
        List<(DisplayInfo Info, IBrightnessBackend? Backend, int Brightness, int? Contrast)> found,
        Dictionary<string, int> editVersionsAtStart)
    {
        var old = _all.ToList();
        _all.Clear();
        foreach (var (info, backend, brightness, contrast) in found)
        {
            var monitor = new MonitorViewModel(info, backend, brightness, contrast);
            monitor.BrightnessEdited += (_, _) =>
            {
                UpdateAllSlider();
                BrightnessChanged?.Invoke(this, EventArgs.Empty);
            };

            // 探している間に変えられていたら、探し始めたときに読んだ値ではなく、変えたあとの値を引き継いで書き直す
            var previous = old.FirstOrDefault(m => m.IsSupported && string.Equals(m.Id, info.Id, StringComparison.OrdinalIgnoreCase));
            if (previous is not null && monitor.IsSupported
                && (!editVersionsAtStart.TryGetValue(previous.Id, out var version) || version != previous.EditVersion))
            {
                monitor.SetBrightness(previous.Percent);
                if (previous.HasContrast)
                {
                    monitor.SetContrast((int)Math.Round(previous.Contrast));
                }
            }

            _all.Add(monitor);
        }

        // 表示を差し替えてから古い接続を閉じる。書き込み待ちを書き終えるまで待つので、裏のスレッドで行う
        Monitors.Clear();
        foreach (var monitor in old)
        {
            _ = Task.Run(monitor.Dispose);
        }

        IsScanning = false;
        Log.Info($"モニターを検出: {string.Join(", ", _all.Select(m => $"{m.Info.Label} {m.Info.FriendlyName} [{m.Kind}] {m.Percent}%"))}");
        ApplySettings();
        BrightnessChanged?.Invoke(this, EventArgs.Empty);
        ScanCompleted?.Invoke(this, EventArgs.Empty);
    }

    private void UpdateAllSlider()
    {
        var supported = Monitors.Where(m => m.IsSupported).ToList();
        AllMonitors.IsVisible = _settings.Current.General.ShowAllMonitorsSlider && supported.Count >= 2;
        if (BrightnessMath.Average(supported.Select(m => m.Percent)) is { } average)
        {
            AllMonitors.Sync(average);
        }
    }

    private List<MonitorViewModel> GetAdjustTargets()
    {
        var supported = Monitors.Where(m => m.IsSupported).ToList();
        if (_settings.Current.General.AdjustTarget == AdjustTarget.UnderCursor && NativeMethods.GetCursorPos(out var cursor))
        {
            var under = supported.Where(m => m.Info.Bounds.Contains(cursor)).ToList();
            if (under.Count > 0)
            {
                return under;
            }
        }

        return supported;
    }
}
