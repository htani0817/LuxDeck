using BrightDeck.App.ViewModels;
using BrightDeck.Core.Brightness;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace BrightDeck.App.Views.Settings;

/// <summary>保存したプリセットの名前の変更・上書き・削除。</summary>
public sealed partial class PresetsPage : SettingsPageBase
{
    protected override string PageTitle => "プリセット";

    protected override bool RebuildOnMonitorsChange => true;

    protected override void Build()
    {
        AddNote("モニターごとの明るさに名前を付けて保存し、フライアウトの「プリセット」・右クリックメニュー・ホットキーから呼び出せます。保存したときにつながっていなかったモニターと、隠したモニターは変えません。");

        foreach (var preset in Current.Presets.ToList())
        {
            Add(CreateRow(preset));
        }

        if (Current.Presets.Count == 0)
        {
            AddNote("プリセットはまだありません。");
        }

        Add(new Button
        {
            Content = Row(new FontIcon { Glyph = Glyphs.Add, FontSize = 14 }, new TextBlock { Text = "今の明るさを保存" }),
            Margin = new Thickness(0, 8, 0, 0),
            IsEnabled = Brightness.Capture().Any(),
        }.Also(b => b.Click += (_, _) =>
        {
            Current.Presets.Add(BrightnessPreset.Capture($"プリセット {Current.Presets.Count + 1}", Brightness.Capture()));
            Save();
            Rebuild();
        }));
    }

    private UIElement CreateRow(BrightnessPreset preset)
    {
        var nameBox = new TextBox { Text = preset.Name, MinWidth = 200 };
        nameBox.LostFocus += (_, _) =>
        {
            var value = nameBox.Text.Trim();
            if (value.Length > 0 && value != preset.Name)
            {
                preset.Name = value;
                Save();
            }
        };

        var apply = TextButton("適用", () => Brightness.ApplyPreset(preset, showOsd: false), accent: true);
        var overwrite = IconButton(Glyphs.Refresh, "今の明るさで上書き", () =>
        {
            var captured = BrightnessPreset.Capture(preset.Name, Brightness.Capture());
            preset.Monitors = captured.Monitors;
            Save();
            Rebuild();
        });
        var delete = IconButton(Glyphs.Delete, "削除", () =>
        {
            Current.Presets.Remove(preset);
            Save();
            Rebuild();
        });

        // 見出しの代わりに名前の入力欄を置く
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var left = new StackPanel { Spacing = 4 };
        left.Children.Add(nameBox);
        left.Children.Add(new TextBlock
        {
            Text = Describe(preset),
            TextWrapping = TextWrapping.Wrap,
            Style = (Style)Application.Current.Resources["SecondaryCaptionTextBlockStyle"],
        });
        grid.Children.Add(left);

        var right = Row(apply, overwrite, delete);
        Grid.SetColumn(right, 2);
        grid.Children.Add(right);

        return new Border
        {
            Style = (Style)Application.Current.Resources["CardBorderStyle"],
            Padding = new Thickness(16, 12, 12, 12),
            Child = grid,
        };
    }

    /// <summary>「DELL U2720Q 60%・ディスプレイ 2 (上) 40%」のような中身の説明。</summary>
    private static string Describe(BrightnessPreset preset)
    {
        var parts = new List<string>();
        foreach (var (id, percent) in preset.Monitors)
        {
            var monitor = Brightness.AllConnected.FirstOrDefault(m => string.Equals(m.Id, id, StringComparison.OrdinalIgnoreCase));
            parts.Add($"{monitor?.Name ?? "（未接続のモニター）"} {percent}%");
        }

        return parts.Count == 0 ? "モニターの値がありません" : string.Join("・", parts);
    }
}
