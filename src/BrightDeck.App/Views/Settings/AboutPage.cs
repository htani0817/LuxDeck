using System.Reflection;
using BrightDeck.App.Services;
using BrightDeck.App.ViewModels;

namespace BrightDeck.App.Views.Settings;

public sealed partial class AboutPage : SettingsPageBase
{
    protected override string PageTitle => "バージョン情報";

    protected override void Build()
    {
        var version = Assembly.GetExecutingAssembly().GetName().Version?.ToString(3) ?? "0.0.0";
        AddCard("BrightDeck", $"バージョン {version}\nWindows 11 向けのモニター明るさ調整", Glyphs.Brightness, null);

        AddSection("データの場所");
        AddCard("設定とログのフォルダー", AppPaths.DataDirectory, "", TextButton("開く", () =>
        {
            Directory.CreateDirectory(AppPaths.DataDirectory);
            _ = Windows.System.Launcher.LaunchFolderPathAsync(AppPaths.DataDirectory);
        }));

        AddSection("終了");
        AddCard("BrightDeck を終了する", "通知領域のアイコンも消えます。モニターの明るさはそのまま残ります。", "", TextButton("終了", () => App.Current.Quit()));

        AddSection("注意");
        AddNote("外付けモニターの明るさは DDC/CI（PC からモニターの設定を変える仕組み）で変えます。モニター本体のメニューで DDC/CI がオフになっているもの、USB ドック・変換アダプター・KVM スイッチ経由のものは変えられないことがあります。ノート PC の画面は Windows の機能（WMI）で変えます。");
    }
}
