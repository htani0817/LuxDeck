using System.ComponentModel;
using BrightDeck.App.Services;
using BrightDeck.App.ViewModels;
using BrightDeck.App.Win32;
using BrightDeck.Core.Brightness;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Windows.Graphics;

namespace BrightDeck.App.Views;

/// <summary>トレイアイコンを押したときに出る明るさのパネル。</summary>
public sealed partial class FlyoutWindow : Window
{
    private const double WidthDip = 440;
    private const double MarginDip = 12;

    private readonly BrightnessService _brightness;
    private readonly SettingsService _settings;
    private readonly IntPtr _hwnd;
    private DateTime _lastHidden = DateTime.MinValue;
    private TaskbarEdge _edge = TaskbarEdge.Bottom;
    private Point _anchor;
    private bool _repositionPending;

    internal FlyoutWindow(BrightnessService brightness, SettingsService settings)
    {
        _brightness = brightness;
        _settings = settings;
        InitializeComponent();

        _hwnd = WindowHelper.GetHwnd(this);

        var presenter = OverlappedPresenter.Create();
        presenter.IsResizable = false;
        presenter.IsMaximizable = false;
        presenter.IsMinimizable = false;
        presenter.IsAlwaysOnTop = true;
        presenter.SetBorderAndTitleBar(hasBorder: true, hasTitleBar: false);
        AppWindow.SetPresenter(presenter);
        AppWindow.IsShownInSwitchers = false;
        AppWindow.Title = "BrightDeck";

        Activated += OnActivated;
        AppWindow.Closing += (_, e) =>
        {
            // 閉じずに隠す（Alt+F4 など）
            e.Cancel = true;
            Hide();
        };

        MonitorList.ItemsSource = _brightness.Monitors;
        _brightness.MonitorsChanged += (_, _) => OnMonitorsChanged();

        // まとめて動かすスライダーは ViewModel とつなぐ（一覧の外にあるので x:Bind ではなくコードで結ぶ）
        var all = _brightness.AllMonitors;
        all.PropertyChanged += OnAllMonitorsPropertyChanged;
        AllSlider.ValueChanged += (_, e) =>
        {
            all.Brightness = e.NewValue;
            AllValueText.Text = Bind.Percent(e.NewValue);
        };
        SyncAllCard();
        OnMonitorsChanged();

        // 一覧の高さが変わったら（コントラストの行を開いた、モニターが増えたなど）、ウィンドウの高さも合わせる
        // （スクロールの中身は表示領域いっぱいに広げられて縮んだことが分からないので、一覧の大きさで見る）
        ListPanel.SizeChanged += (_, _) => ScheduleReposition();
    }

    public bool IsShown => AppWindow.IsVisible;

    /// <summary>トレイアイコンのクリックで開閉する。</summary>
    public void Toggle()
    {
        if (IsShown)
        {
            Hide();
            return;
        }

        // アイコンを押した瞬間にフライアウトのフォーカスが外れて閉じた直後なら、開き直さない
        if (DateTime.UtcNow - _lastHidden < TimeSpan.FromMilliseconds(300))
        {
            return;
        }

        Show();
    }

    public void Show()
    {
        NativeMethods.GetCursorPos(out _anchor);
        _edge = WindowHelper.GetTaskbarEdge();
        Reposition();

        Root.Opacity = 0;
        AppWindow.Show();
        Activate();
        NativeMethods.SetForegroundWindow(_hwnd);

        // 初回は表示するまで中身の高さが決まらないので、レイアウト後に合わせ直してから動かす
        DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () =>
        {
            Reposition();
            PlayShowAnimation();
        });

        // モニター本体のボタンなどで変えられているかもしれないので、開くたびに読み直す
        _brightness.RefreshValues();
    }

    /// <summary>
    /// 見た目の確認用。指定した点のあるモニターに、フォーカスを奪わずに表示する（全画面のゲーム中などでも邪魔をしない）。
    /// </summary>
    internal void ShowPreview(Point anchor)
    {
        _edge = TaskbarEdge.Bottom;
        _anchor = anchor;
        Reposition();
        NativeMethods.ShowWindow(_hwnd, NativeMethods.SwShowNoActivate);
        DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, Reposition);
    }

    public void Hide()
    {
        if (!AppWindow.IsVisible)
        {
            return;
        }

        _lastHidden = DateTime.UtcNow;
        AppWindow.Hide();
    }

    private void OnActivated(object sender, WindowActivatedEventArgs args)
    {
        if (args.WindowActivationState != WindowActivationState.Deactivated)
        {
            return;
        }

        // メニューを開いたことでフォーカスが移った場合は閉じない。メニューが閉じた時点で、
        // フライアウトにフォーカスが戻っていなければ（外をクリックしていれば）閉じる
        var popups = Root.XamlRoot is { } root ? VisualTreeHelper.GetOpenPopupsForXamlRoot(root) : [];
        if (popups.Count == 0)
        {
            Hide();
            return;
        }

        foreach (var popup in popups)
        {
            popup.Closed += OnPopupClosed;
        }
    }

    private void OnPopupClosed(object? sender, object e)
    {
        if (sender is Popup popup)
        {
            popup.Closed -= OnPopupClosed;
        }

        DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () =>
        {
            var stillOpen = Root.XamlRoot is { } root && VisualTreeHelper.GetOpenPopupsForXamlRoot(root).Count > 0;
            if (!stillOpen && NativeMethods.GetForegroundWindow() != _hwnd)
            {
                Hide();
            }
        });
    }

    private void OnMonitorsChanged()
    {
        var scanning = _brightness.IsScanning && _brightness.Monitors.Count == 0;
        ScanningPanel.Visibility = scanning ? Visibility.Visible : Visibility.Collapsed;
        EmptyText.Visibility = !scanning && _brightness.Monitors.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        ScheduleReposition();
    }

    private void OnAllMonitorsPropertyChanged(object? sender, PropertyChangedEventArgs e) => SyncAllCard();

    private void SyncAllCard()
    {
        var all = _brightness.AllMonitors;
        AllCard.Visibility = all.IsVisible ? Visibility.Visible : Visibility.Collapsed;
        if (AllSlider.Value != all.Brightness)
        {
            AllSlider.Value = all.Brightness;
        }

        AllValueText.Text = Bind.Percent(all.Brightness);
    }

    private void ScheduleReposition()
    {
        if (!IsShown || _repositionPending)
        {
            return;
        }

        _repositionPending = true;
        DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () =>
        {
            _repositionPending = false;
            if (IsShown)
            {
                Reposition();
            }
        });
    }

    /// <summary>タスクバーの位置に合わせて、通知領域のそばに置く。高さは中身に合わせ、画面に収まらなければスクロールさせる。</summary>
    private void Reposition()
    {
        var (work, _, scale) = WindowHelper.GetMonitorAt(_anchor);
        var width = (int)Math.Round(WidthDip * scale);
        var margin = (int)Math.Round(MarginDip * scale);

        // 枠のぶん中身の表示領域は外側より小さいので、中身の大きさで測ってから枠の高さを足す
        var frameWidth = AppWindow.Size.Width - AppWindow.ClientSize.Width;
        var frameHeight = AppWindow.Size.Height - AppWindow.ClientSize.Height;
        Root.Measure(new Windows.Foundation.Size((width - frameWidth) / scale, double.PositiveInfinity));
        var contentHeight = (int)Math.Ceiling(Math.Max(Root.DesiredSize.Height, 160) * scale);
        var height = Math.Min(contentHeight + frameHeight, work.Height - (margin * 2));

        var x = _edge == TaskbarEdge.Left ? work.Left + margin : work.Right - width - margin;
        var y = _edge == TaskbarEdge.Top ? work.Top + margin : work.Bottom - height - margin;
        AppWindow.MoveAndResize(new RectInt32(x, y, width, height));
    }

    private void PlayShowAnimation()
    {
        var from = _edge switch
        {
            TaskbarEdge.Top => -24,
            TaskbarEdge.Left or TaskbarEdge.Right => 0,
            _ => 24,
        };

        var ease = new ExponentialEase { EasingMode = EasingMode.EaseOut, Exponent = 6 };
        var slide = new DoubleAnimation { From = from, To = 0, Duration = TimeSpan.FromMilliseconds(260), EasingFunction = ease };
        var fade = new DoubleAnimation { From = 0, To = 1, Duration = TimeSpan.FromMilliseconds(140) };
        Storyboard.SetTarget(slide, SlideTransform);
        Storyboard.SetTargetProperty(slide, "Y");
        Storyboard.SetTarget(fade, Root);
        Storyboard.SetTargetProperty(fade, "Opacity");

        var storyboard = new Storyboard();
        storyboard.Children.Add(slide);
        storyboard.Children.Add(fade);
        storyboard.Begin();
    }

    // ---- 見出し・下の帯 ----

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == Windows.System.VirtualKey.Escape)
        {
            Hide();
            e.Handled = true;
        }
    }

    private void OnRescanClick(object sender, RoutedEventArgs e) => _brightness.Rescan();

    private void OnOpenSettingsClick(object sender, RoutedEventArgs e)
    {
        Hide();
        App.Current.OpenSettings();
    }

    private void OnOpenDisplaySettingsClick(object sender, RoutedEventArgs e)
    {
        Hide();
        _ = Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:display"));
    }

    private void OnOpenNightLightClick(object sender, RoutedEventArgs e)
    {
        Hide();
        _ = Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:nightlight"));
    }

    private void OnPresetMenuOpening(object sender, object e)
    {
        PresetMenu.Items.Clear();
        foreach (var preset in _settings.Current.Presets)
        {
            var item = new MenuFlyoutItem { Text = preset.Name, Icon = new FontIcon { Glyph = Glyphs.Brightness } };
            item.Click += (_, _) => _brightness.ApplyPreset(preset, showOsd: false);
            PresetMenu.Items.Add(item);
        }

        if (_settings.Current.Presets.Count == 0)
        {
            PresetMenu.Items.Add(new MenuFlyoutItem { Text = "保存したプリセットはありません", IsEnabled = false });
        }

        PresetMenu.Items.Add(new MenuFlyoutSeparator());
        var save = new MenuFlyoutItem
        {
            Text = "今の明るさを保存...",
            Icon = new FontIcon { Glyph = Glyphs.Add },
            IsEnabled = _brightness.Capture().Any(),
        };
        save.Click += (_, _) =>
        {
            PresetNameBox.Text = "";
            SavePresetFlyout.ShowAt(PresetButton);
            PresetNameBox.Focus(FocusState.Programmatic);
        };
        PresetMenu.Items.Add(save);

        var manage = new MenuFlyoutItem { Text = "プリセットを管理...", Icon = new FontIcon { Glyph = Glyphs.Settings } };
        manage.Click += (_, _) =>
        {
            Hide();
            App.Current.OpenSettings("presets");
        };
        PresetMenu.Items.Add(manage);
    }

    private void OnPresetNameKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == Windows.System.VirtualKey.Enter)
        {
            OnSavePresetClick(sender, e);
            e.Handled = true;
        }
    }

    private void OnSavePresetClick(object sender, RoutedEventArgs e)
    {
        var name = PresetNameBox.Text.Trim();
        if (name.Length == 0)
        {
            name = $"プリセット {_settings.Current.Presets.Count + 1}";
        }

        _settings.Current.Presets.Add(BrightnessPreset.Capture(name, _brightness.Capture()));
        _settings.NotifyChanged();
        SavePresetFlyout.Hide();
    }

    // ---- モニター ----

    private void OnExpandClick(object sender, RoutedEventArgs e)
    {
        if (((FrameworkElement)sender).Tag is MonitorViewModel monitor)
        {
            monitor.IsExpanded = !monitor.IsExpanded;
        }
    }

    private void OnMonitorMoreClick(object sender, RoutedEventArgs e)
    {
        if (((FrameworkElement)sender).Tag is not MonitorViewModel monitor)
        {
            return;
        }

        var menu = new MenuFlyout { Placement = FlyoutPlacementMode.BottomEdgeAlignedRight };

        if (monitor.IsSupported)
        {
            var levels = new MenuFlyoutSubItem { Text = "明るさ", Icon = new FontIcon { Glyph = Glyphs.Brightness } };
            foreach (var level in new[] { 0, 25, 50, 75, 100 })
            {
                var item = new MenuFlyoutItem { Text = $"{level}%" };
                item.Click += (_, _) => monitor.SetBrightness(level);
                levels.Items.Add(item);
            }

            menu.Items.Add(levels);
            menu.Items.Add(new MenuFlyoutSeparator());
        }

        var hide = new MenuFlyoutItem { Text = "このモニターを一覧から隠す", Icon = new FontIcon { Glyph = Glyphs.Hide } };
        hide.Click += (_, _) =>
        {
            _brightness.GetOrCreateCustomization(monitor.Id).Hidden = true;
            _settings.NotifyChanged();
        };
        menu.Items.Add(hide);

        var rename = new MenuFlyoutItem { Text = "名前を変える・隠したモニターを戻す...", Icon = new FontIcon { Glyph = Glyphs.Edit } };
        rename.Click += (_, _) =>
        {
            Hide();
            App.Current.OpenSettings("monitors");
        };
        menu.Items.Add(rename);

        menu.ShowAt((FrameworkElement)sender);
    }

    private void OnSliderWheel(object sender, PointerRoutedEventArgs e)
    {
        // スライダーの上でホイールを回すと明るさを変える（刻みは設定の値）
        var slider = (Slider)sender;
        var delta = e.GetCurrentPoint(slider).Properties.MouseWheelDelta;
        var step = _settings.Current.General.StepPercent;
        slider.Value = BrightnessMath.Step((int)Math.Round(slider.Value), step, Math.Sign(delta));
        e.Handled = true;
    }
}
