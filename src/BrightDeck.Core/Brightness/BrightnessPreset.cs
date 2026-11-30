namespace BrightDeck.Core.Brightness;

/// <summary>モニターごとの明るさに名前を付けて保存したもの（「昼」「夜」「映画」など）。</summary>
public sealed class BrightnessPreset
{
    public Guid Id { get; set; } = Guid.NewGuid();

    public string Name { get; set; } = "";

    /// <summary>キーはモニターの ID、値は明るさ（0〜100%）。</summary>
    public Dictionary<string, int> Monitors { get; set; } = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>今の明るさからプリセットを作る。</summary>
    public static BrightnessPreset Capture(string name, IEnumerable<(string MonitorId, int Percent)> current)
    {
        var preset = new BrightnessPreset { Name = name };
        foreach (var (id, percent) in current)
        {
            preset.Monitors[id] = BrightnessMath.Clamp(percent);
        }

        return preset;
    }

    /// <summary>
    /// 今つながっているモニターのうち、このプリセットに値があるものと、その明るさ。
    /// 保存したときに無かったモニターは変えない。
    /// </summary>
    public IEnumerable<(string MonitorId, int Percent)> Plan(IEnumerable<string> connectedMonitorIds)
    {
        foreach (var id in connectedMonitorIds)
        {
            if (TryGetValue(id, out var percent))
            {
                yield return (id, percent);
            }
        }
    }

    private bool TryGetValue(string id, out int percent)
    {
        // JSON から読んだ辞書は大文字小文字を区別するので、区別せずに探す
        foreach (var (key, value) in Monitors)
        {
            if (string.Equals(key, id, StringComparison.OrdinalIgnoreCase))
            {
                percent = BrightnessMath.Clamp(value);
                return true;
            }
        }

        percent = 0;
        return false;
    }
}
