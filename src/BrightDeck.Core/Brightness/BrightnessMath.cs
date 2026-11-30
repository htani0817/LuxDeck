namespace BrightDeck.Core.Brightness;

/// <summary>明るさの値（0〜100%）とモニターが返す生の値の変換。</summary>
public static class BrightnessMath
{
    public static int Clamp(int percent) => Math.Clamp(percent, 0, 100);

    /// <summary>モニターの値（0〜<paramref name="max"/>）を 0〜100% にする。最大値が 0 以下なら 0。</summary>
    public static int ToPercent(uint raw, uint max) =>
        max == 0 ? 0 : Clamp((int)Math.Round(Math.Min(raw, max) * 100.0 / max));

    /// <summary>0〜100% をモニターの値（0〜<paramref name="max"/>）にする。</summary>
    public static uint FromPercent(int percent, uint max) =>
        (uint)Math.Round(Clamp(percent) * (double)max / 100.0);

    /// <summary>
    /// ホイールやホットキーで段階的に変える。今の値が刻みの途中（例: 刻み 5 で 43%）なら、
    /// まず刻みの倍数（上げるなら 45%、下げるなら 40%）にそろえる。
    /// </summary>
    public static int Step(int current, int step, int direction)
    {
        current = Clamp(current);
        if (step <= 0 || direction == 0)
        {
            return current;
        }

        var remainder = current % step;
        int next;
        if (direction > 0)
        {
            next = current - remainder + step;
        }
        else
        {
            next = remainder == 0 ? current - step : current - remainder;
        }

        return Clamp(next);
    }

    /// <summary>まとめて動かすスライダーに出す値（明るさを変えられるモニターの平均）。対象が無ければ null。</summary>
    public static int? Average(IEnumerable<int> values)
    {
        var list = values.ToList();
        return list.Count == 0 ? null : (int)Math.Round(list.Average());
    }
}
