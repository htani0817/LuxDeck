using BrightDeck.App.Services;
using BrightDeck.App.ViewModels;
using BrightDeck.Core.Settings;
using Microsoft.UI.Xaml.Controls;

namespace BrightDeck.App.Views.Settings;

public sealed partial class GeneralPage : SettingsPageBase
{
    private static readonly (string Label, AppTheme Value)[] s_themes =
    [
        ("システムに合わせる", AppTheme.System),
        ("ダーク", AppTheme.Dark),
        ("ライト", AppTheme.Light),
    ];

    private static readonly (string Label, AdjustTarget Value)[] s_targets =
    [
        ("すべてのモニター", AdjustTarget.All),
        ("マウスポインターがあるモニター", AdjustTarget.UnderCursor),
    ];

    protected override string PageTitle => "一般";

    protected override void Build()
    {
        var general = Current.General;

        AddSection("外観");
        AddCard("テーマ", "ダークは黒、ライトは白の背景で表示します。", "", Choice(s_themes, general.Theme, theme =>
        {
            general.Theme = theme;
            Save();
        }));

        AddSection("起動");
        AddCard("Windows の起動時に BrightDeck を開始する", "サインインすると通知領域に常駐します。", "", Toggle(general.LaunchAtStartup, on =>
        {
            general.LaunchAtStartup = on;
            try
            {
                StartupRegistration.Set(on);
            }
            catch (Exception ex) when (ex is UnauthorizedAccessException or IOException)
            {
                Log.Error("自動起動の登録に失敗", ex);
            }

            Save();
        }));

        AddSection("フライアウト");
        AddCard("「すべてのモニター」のスライダーを表示する", "明るさを変えられるモニターが 2 台以上あるとき、一番上にまとめて動かすスライダーを出します。", Glyphs.Monitors, Toggle(general.ShowAllMonitorsSlider, on =>
        {
            general.ShowAllMonitorsSlider = on;
            Save();
        }));

        AddSection("ホイールとホットキー");
        var step = new NumberBox
        {
            Minimum = 1,
            Maximum = 25,
            Value = general.StepPercent,
            SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact,
            MinWidth = 120,
        };
        step.ValueChanged += (_, args) =>
        {
            if (!double.IsNaN(args.NewValue))
            {
                general.StepPercent = (int)args.NewValue;
                Save();
            }
        };
        AddCard("1 段で変える明るさ（%）", "トレイアイコン・スライダーの上でホイールを回したときと、明るさのホットキーで使います。", "", step);

        AddCard("変えるモニター", "トレイアイコンの上でのホイールと、明るさのホットキーで変えるモニターです。", Glyphs.Monitor, Choice(s_targets, general.AdjustTarget, target =>
        {
            general.AdjustTarget = target;
            Save();
        }));

        AddCard("画面下に通知（OSD）を表示する", "ホットキーで明るさやプリセットを変えたときに表示します。", "", Toggle(general.ShowOsd, on =>
        {
            general.ShowOsd = on;
            Save();
        }));
    }
}
