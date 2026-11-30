using BrightDeck.Core.Brightness;
using BrightDeck.Core.Hotkeys;
using BrightDeck.Core.Settings;

namespace BrightDeck.Core.Tests;

public sealed class SettingsTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "BrightDeckTests-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        if (Directory.Exists(_dir))
        {
            Directory.Delete(_dir, recursive: true);
        }
    }

    [Fact]
    public void ファイルが無ければ既定値()
    {
        var settings = new SettingsStore(Path.Combine(_dir, "settings.json")).Load();
        Assert.Equal(5, settings.General.StepPercent);
        Assert.Contains(settings.Hotkeys, h => h.Action == HotkeyAction.ToggleFlyout);
    }

    [Fact]
    public void 保存して読み直せる()
    {
        var store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        var settings = new AppSettings();
        settings.General.Theme = AppTheme.Dark;
        settings.Monitors["mon-a"] = new MonitorCustomization { DisplayName = "左", Hidden = true };
        settings.Presets.Add(BrightnessPreset.Capture("夜", [("mon-a", 20), ("mon-b", 35)]));
        store.Save(settings);

        var loaded = store.Load();
        Assert.Equal(AppTheme.Dark, loaded.General.Theme);
        Assert.Equal("左", loaded.Monitors["mon-a"].DisplayName);
        Assert.Equal(35, loaded.Presets.Single().Monitors["mon-b"]);
    }

    [Fact]
    public void 範囲外の値を直す()
    {
        var path = Path.Combine(_dir, "settings.json");
        Directory.CreateDirectory(_dir);
        File.WriteAllText(path, """
            { "general": { "stepPercent": 99, "theme": "Dark" }, "presets": [ { "name": "x", "monitors": { "a": 150 } } ], "monitors": null }
            """);

        var loaded = new SettingsStore(path).Load();
        Assert.Equal(25, loaded.General.StepPercent);
        Assert.Equal(100, loaded.Presets[0].Monitors["a"]);
        Assert.NotNull(loaded.Monitors);
    }

    [Fact]
    public void 壊れたファイルは退避して既定値()
    {
        var path = Path.Combine(_dir, "settings.json");
        Directory.CreateDirectory(_dir);
        File.WriteAllText(path, "{ 壊れている");

        var loaded = new SettingsStore(path).Load();
        Assert.Equal(AppTheme.System, loaded.General.Theme);
        Assert.Single(Directory.GetFiles(_dir, "settings.json.broken-*"));
    }

    [Fact]
    public void プリセットはつながっているモニターだけに当てる()
    {
        var preset = BrightnessPreset.Capture("昼", [("MON-A", 80), ("mon-b", 60)]);
        var plan = preset.Plan(["mon-a", "mon-c"]).ToList();
        Assert.Equal([("mon-a", 80)], plan);
    }
}
