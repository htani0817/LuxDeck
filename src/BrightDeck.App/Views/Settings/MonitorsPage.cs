using BrightDeck.App.ViewModels;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace BrightDeck.App.Views.Settings;

/// <summary>つながっているモニターの名前の変更と、一覧から隠す設定。</summary>
public sealed partial class MonitorsPage : SettingsPageBase
{
    protected override string PageTitle => "モニター";

    protected override bool RebuildOnMonitorsChange => true;

    protected override void Build()
    {
        AddNote("名前を空にすると、モニターが名乗る機種名に戻ります。隠したモニターはフライアウトに出ず、ホイール・ホットキー・プリセットでも変わりません。");

        if (Brightness.IsScanning && Brightness.AllConnected.Count == 0)
        {
            AddNote("モニターを探しています...");
            return;
        }

        if (Brightness.AllConnected.Count == 0)
        {
            AddNote("モニターが見つかりません。");
            return;
        }

        foreach (var monitor in Brightness.AllConnected)
        {
            var custom = Brightness.GetCustomization(monitor.Id);

            var nameBox = new TextBox
            {
                Text = custom?.DisplayName ?? "",
                PlaceholderText = monitor.DefaultName,
                MinWidth = 220,
            };
            nameBox.LostFocus += (_, _) =>
            {
                var value = nameBox.Text.Trim();
                var target = Brightness.GetOrCreateCustomization(monitor.Id);
                var newName = value.Length == 0 ? null : value;
                if (target.DisplayName != newName)
                {
                    target.DisplayName = newName;
                    Save();
                }
            };

            var visible = Toggle(custom?.Hidden != true, on =>
            {
                Brightness.GetOrCreateCustomization(monitor.Id).Hidden = !on;
                Save();
            });
            visible.OnContent = "表示";
            visible.OffContent = "隠す";

            var description = monitor.IsSupported
                ? $"{monitor.Info.Label}・{monitor.Kind}{(monitor.HasContrast ? "（コントラストも変更可）" : "")}"
                : $"{monitor.Info.Label}・明るさを変えられません（モニター本体のメニューで DDC/CI をオンにすると使えることがあります）";

            AddCard(monitor.DefaultName, description, Glyphs.ForMonitor(monitor.Info.IsInternal), Row(nameBox, visible));
        }

        AddSection("見つからないとき");
        Add(TextButton("モニターを探し直す", Brightness.Rescan).Also(b => b.Margin = new Thickness(0, 4, 0, 0)));
    }
}
