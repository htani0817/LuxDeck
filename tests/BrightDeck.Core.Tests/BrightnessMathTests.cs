using BrightDeck.Core.Brightness;

namespace BrightDeck.Core.Tests;

public sealed class BrightnessMathTests
{
    [Theory]
    [InlineData(0u, 100u, 0)]
    [InlineData(50u, 100u, 50)]
    [InlineData(100u, 100u, 100)]
    [InlineData(127u, 255u, 50)]
    [InlineData(300u, 100u, 100)] // 最大値を超える値は 100%
    [InlineData(10u, 0u, 0)] // 最大値 0 のモニターは 0%
    public void ToPercent(uint raw, uint max, int expected) => Assert.Equal(expected, BrightnessMath.ToPercent(raw, max));

    [Theory]
    [InlineData(50, 100u, 50u)]
    [InlineData(50, 255u, 128u)]
    [InlineData(120, 100u, 100u)]
    [InlineData(-5, 100u, 0u)]
    public void FromPercent(int percent, uint max, uint expected) => Assert.Equal(expected, BrightnessMath.FromPercent(percent, max));

    [Theory]
    [InlineData(40, 5, 1, 45)]
    [InlineData(40, 5, -1, 35)]
    [InlineData(43, 5, 1, 45)] // 刻みの途中なら倍数にそろえる
    [InlineData(43, 5, -1, 40)]
    [InlineData(98, 5, 1, 100)]
    [InlineData(2, 5, -1, 0)]
    [InlineData(100, 5, 1, 100)]
    [InlineData(0, 5, -1, 0)]
    [InlineData(50, 5, 0, 50)]
    public void Step(int current, int step, int direction, int expected) =>
        Assert.Equal(expected, BrightnessMath.Step(current, step, direction));

    [Fact]
    public void Average()
    {
        Assert.Equal(55, BrightnessMath.Average([40, 70]));
        Assert.Null(BrightnessMath.Average([]));
    }
}
