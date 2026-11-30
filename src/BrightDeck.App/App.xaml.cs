using BrightDeck.App.Services;
using BrightDeck.App.ViewModels;
using BrightDeck.App.Views;
using BrightDeck.App.Win32;
using BrightDeck.Core.Hotkeys;
using BrightDeck.Core.Settings;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;

namespace BrightDeck.App;

/// <summary>
/// アプリ全体の組み立て。メインウィンドウは持たず、トレイアイコンに常駐する。
/// </summary>
public partial class App : Application
{
    private const string MutexName = @"Local\BrightDeck.SingleInstance";
    private const string ActivateEventName = @"Local\BrightDeck.Activate";
    private const uint WmDisplayChange = 0x007E;

    /// <summary>右クリックメニューの「明るさ」に並べる値。</summary>
    private static readonly int[] s_quickLevels = [0, 25, 50, 75, 100];

    private Mutex? _singleInstance;
    private EventWaitHandle? _activateEvent;
    private DispatcherQueue? _dispatcher;
    private MessageWindow? _messageWindow;
    private TrayIcon? _tray;
    private HotkeyManager? _hotkeys;
    private FlyoutWindow? _flyout;
    private OsdWindow? _osd;
    private SettingsWindow? _settingsWindow;
    private DispatcherQueueTimer? _trayUpdateTimer;
    private DispatcherQueueTimer? _rescanTimer;
    private AppTheme _appliedTheme;

    public App()
    {
        InitializeComponent();
        UnhandledException += (_, e) =>
        {
            Log.Error("想定外のエラー", e.Exception);
            e.Handled = true;
        };
    }

    public static new App Current => (App)Application.Current;

    internal SettingsService Settings { get; private set; } = null!;

    internal BrightnessService Brightness { get; private set; } = null!;

    /// <summary>確認用の起動では作らないので null。</summary>
    internal HotkeyManager? Hotkeys => _hotkeys;

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        var commandLine = Environment.GetCommandLineArgs();

        // 見た目確認用の起動（--preview-*）は、動いている BrightDeck に触れない別のインスタンスとして動かす
        // （二重起動の判定・トレイ・ホットキー・設定の保存を使わない）
        var isPreview = commandLine.Any(a => a.StartsWith("--preview-", StringComparison.Ordinal));

        DispatcherShutdownMode = DispatcherShutdownMode.OnExplicitShutdown;
        _dispatcher = DispatcherQueue.GetForCurrentThread();
        if (!isPreview && !TryStartSingleInstance())
        {
            Exit();
            return;
        }

        Settings = new SettingsService(_dispatcher, readOnly: isPreview);
        if (isPreview)
        {
            PrepareSettingsForPreview(commandLine);
        }

        Brightness = new BrightnessService(_dispatcher, Settings);
        _flyout = new FlyoutWindow(Brightness, Settings);
        _osd = new OsdWindow();
        ApplyTheme();
        Settings.Changed += (_, _) =>
        {
            Brightness.ApplySettings();
            _hotkeys?.Apply(Settings.Current.Hotkeys);
            if (Settings.Current.General.Theme != _appliedTheme)
            {
                ApplyTheme();
            }
        };

        Brightness.Rescan();

        if (isPreview)
        {
            try
            {
                ShowPreviewFromArgs(commandLine);
            }
            catch (Exception ex)
            {
                Log.Error("確認用表示に失敗", ex);
            }

            return;
        }

        _messageWindow = new MessageWindow();
        _messageWindow.MessageReceived += OnMessage;
        _tray = new TrayIcon(_messageWindow);
        _tray.Invoked += (_, _) => _flyout.Toggle();
        _tray.ContextMenuRequested += (_, point) => ShowTrayMenu(point);
        _tray.WheelScrolled += (_, delta) => Brightness.Adjust(Math.Sign(delta), showOsd: false);
        _tray.TaskbarRecreated += (_, _) => UpdateTrayIcon();

        _hotkeys = new HotkeyManager(_messageWindow);
        _hotkeys.Pressed += (_, binding) => OnHotkey(binding);
        _hotkeys.Apply(Settings.Current.Hotkeys);

        _trayUpdateTimer = _dispatcher.CreateTimer();
        _trayUpdateTimer.Interval = TimeSpan.FromMilliseconds(100);
        _trayUpdateTimer.IsRepeating = false;
        _trayUpdateTimer.Tick += (_, _) => UpdateTrayIcon();

        // モニターの抜き差しや解像度の変更は続けて何度も届くので、落ち着いてから探し直す
        _rescanTimer = _dispatcher.CreateTimer();
        _rescanTimer.Interval = TimeSpan.FromMilliseconds(1500);
        _rescanTimer.IsRepeating = false;
        _rescanTimer.Tick += (_, _) => Brightness.Rescan();

        Brightness.BrightnessChanged += (_, _) => ScheduleTrayUpdate();
        Brightness.MonitorsChanged += (_, _) => ScheduleTrayUpdate();
        Brightness.OsdRequested += (_, message) =>
        {
            if (Settings.Current.General.ShowOsd)
            {
                _osd.Show(message);
            }
        };

        SyncStartupRegistration();
        UpdateTrayIcon();
        Log.Info("起動しました");

        if (!Settings.Current.WelcomeShown)
        {
            // 初めて使う人はアイコンの場所が分からない（「^」の中に隠れることも多い）ので、一度だけ知らせる
            _tray.ShowNotification(
                "BrightDeck を起動しました",
                "通知領域の太陽のアイコンをクリックすると、モニターの明るさを変えられます。見当たらないときはタスクバー右端の「^」の中を確認してください。");
            Settings.Current.WelcomeShown = true;
            Settings.ScheduleSave();
        }

        if (commandLine.Contains("--settings"))
        {
            OpenSettings();
        }
        else if (commandLine.Contains("--show"))
        {
            _flyout.Show();
        }
    }

    /// <summary>二重起動なら、先に動いている方のフライアウトを開いて false を返す。</summary>
    private bool TryStartSingleInstance()
    {
        _singleInstance = new Mutex(true, MutexName, out var createdNew);
        if (!createdNew)
        {
            if (EventWaitHandle.TryOpenExisting(ActivateEventName, out var existing))
            {
                existing.Set();
                existing.Dispose();
            }

            return false;
        }

        _activateEvent = new EventWaitHandle(false, EventResetMode.AutoReset, ActivateEventName);
        ThreadPool.RegisterWaitForSingleObject(_activateEvent, (_, _) => _dispatcher!.TryEnqueue(() => _flyout?.Show()), null, -1, executeOnlyOnce: false);
        return true;
    }

    /// <summary>確認用の起動では、--preview-theme=system|light|dark でテーマを差し替えられる（保存はしない）。</summary>
    private void PrepareSettingsForPreview(string[] commandLine)
    {
        const string ThemeArg = "--preview-theme=";
        var theme = commandLine.FirstOrDefault(a => a.StartsWith(ThemeArg, StringComparison.Ordinal));
        if (theme is not null && Enum.TryParse<AppTheme>(theme[ThemeArg.Length..], ignoreCase: true, out var value))
        {
            Settings.Current.General.Theme = value;
        }
    }

    /// <summary>
    /// 見た目確認用の起動オプション。フォーカスを奪わずに指定モニターへ表示する（x,y はそのモニター上の点）。
    /// --preview-flyout=x,y / --preview-settings=x,y,ページ名 / --preview-osd=x,y
    /// </summary>
    private void ShowPreviewFromArgs(string[] commandLine)
    {
        foreach (var arg in commandLine)
        {
            var eq = arg.IndexOf('=');
            if (!arg.StartsWith("--preview-", StringComparison.Ordinal) || eq < 0 || arg.StartsWith("--preview-theme=", StringComparison.Ordinal))
            {
                continue;
            }

            var parts = arg[(eq + 1)..].Split(',');
            var anchor = new Point { X = int.Parse(parts[0]), Y = int.Parse(parts[1]) };
            switch (arg[..eq])
            {
                case "--preview-flyout":
                    _flyout!.ShowPreview(anchor);
                    return;
                case "--preview-settings":
                    var settingsWindow = GetOrCreateSettingsWindow();
                    settingsWindow.Navigate(parts.Length > 2 ? parts[2] : null);
                    settingsWindow.ShowPreview(anchor);
                    return;
                case "--preview-osd":
                    _osd!.Show(new OsdMessage(Glyphs.Brightness, "明るさ", 60), anchor);
                    return;
            }
        }
    }

    /// <summary>設定ウィンドウを開く。<paramref name="page"/> で最初に出すページを選べる。</summary>
    internal void OpenSettings(string? page = null)
    {
        var window = GetOrCreateSettingsWindow();
        window.Navigate(page);
        window.Activate();
    }

    private SettingsWindow GetOrCreateSettingsWindow()
    {
        if (_settingsWindow is null)
        {
            _settingsWindow = new SettingsWindow();
            _settingsWindow.Closed += (_, _) => _settingsWindow = null;
            WindowHelper.ApplyTheme(_settingsWindow, _appliedTheme);
        }

        return _settingsWindow;
    }

    /// <summary>設定のテーマを、開いているウィンドウと右クリックメニューに当てる。</summary>
    private void ApplyTheme()
    {
        _appliedTheme = Settings.Current.General.Theme;
        foreach (var window in new Window?[] { _flyout, _osd, _settingsWindow })
        {
            if (window is not null)
            {
                WindowHelper.ApplyTheme(window, _appliedTheme);
            }
        }

        // 右クリックメニュー（Win32）も合わせる（1 = AllowDark: Windows に従う、2 = ForceDark、3 = ForceLight）
        try
        {
            NativeMethods.SetPreferredAppMode(_appliedTheme switch
            {
                AppTheme.Dark => 2,
                AppTheme.Light => 3,
                _ => 1,
            });
            NativeMethods.FlushMenuThemes();
        }
        catch (EntryPointNotFoundException)
        {
        }
    }

    internal void Quit()
    {
        Settings.SaveNow();
        _hotkeys?.Dispose();
        _tray?.Dispose();
        Brightness.Dispose();
        _messageWindow?.Dispose();
        _settingsWindow?.Close();
        _singleInstance?.ReleaseMutex();
        Exit();
    }

    private void SyncStartupRegistration()
    {
        // 実行ファイルの場所が変わっていても登録し直す
        try
        {
            StartupRegistration.Set(Settings.Current.General.LaunchAtStartup);
        }
        catch (Exception ex) when (ex is UnauthorizedAccessException or IOException)
        {
            Log.Error("自動起動の登録に失敗", ex);
        }
    }

    private void OnMessage(object? sender, WindowMessageEventArgs e)
    {
        if (e.Message == NativeMethods.WmSettingChange)
        {
            // テーマや拡大率が変わったらアイコンを描き直す
            ScheduleTrayUpdate();
        }
        else if (e.Message == WmDisplayChange)
        {
            _rescanTimer?.Stop();
            _rescanTimer?.Start();
        }
    }

    private void ScheduleTrayUpdate()
    {
        _trayUpdateTimer?.Stop();
        _trayUpdateTimer?.Start();
    }

    private void UpdateTrayIcon()
    {
        if (_tray is null)
        {
            return;
        }

        var light = WindowHelper.IsTaskbarLight();
        var color = light ? 0x1A1A1Au : 0xFFFFFFu;
        var icon = GlyphIconRenderer.Render(Glyphs.Brightness, color, WindowHelper.GetSmallIconSize());

        var supported = Brightness.Monitors.Where(m => m.IsSupported).ToList();
        var tooltip = Brightness.IsScanning && supported.Count == 0
            ? "BrightDeck: モニターを探しています"
            : supported.Count == 0
                ? "BrightDeck: 明るさを変えられるモニターがありません"
                : "BrightDeck\n" + string.Join("\n", supported.Select(m => $"{m.Name}: {m.Percent}%"));
        _tray.Update(icon, tooltip);
    }

    private void ShowTrayMenu(Point point)
    {
        using var menu = new NativeMenu();

        var hasSupported = Brightness.Monitors.Any(m => m.IsSupported);
        var levels = menu.AddSubmenu("すべてのモニターの明るさ", hasSupported);
        foreach (var level in s_quickLevels)
        {
            levels.Add($"{level}%", () => Brightness.SetAll(level));
        }

        var presets = menu.AddSubmenu("プリセット", Settings.Current.Presets.Count > 0 && hasSupported);
        foreach (var preset in Settings.Current.Presets)
        {
            presets.Add(preset.Name, () => Brightness.ApplyPreset(preset, showOsd: false));
        }

        menu.AddSeparator();
        menu.Add("モニターを探し直す", Brightness.Rescan);
        menu.Add("Windows のディスプレイ設定", () => _ = Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:display")));
        menu.Add("BrightDeck の設定", () => OpenSettings());
        menu.AddSeparator();
        menu.Add("終了", Quit);

        menu.Show(_messageWindow!.Handle, point);
    }

    private void OnHotkey(HotkeyBinding binding)
    {
        switch (binding.Action)
        {
            case HotkeyAction.ToggleFlyout:
                _flyout?.Toggle();
                break;
            case HotkeyAction.BrightnessUp:
                Brightness.Adjust(1, showOsd: true);
                break;
            case HotkeyAction.BrightnessDown:
                Brightness.Adjust(-1, showOsd: true);
                break;
            case HotkeyAction.ApplyPreset:
                if (Settings.Current.Presets.FirstOrDefault(p => p.Id == binding.PresetId) is { } preset)
                {
                    Brightness.ApplyPreset(preset, showOsd: true);
                }

                break;
            case HotkeyAction.OpenSettings:
                OpenSettings();
                break;
        }
    }
}
