using System.Text;
using Xunit;

namespace FixtureTests;

public class BasicTests
{
    [Fact] public void Adds_Passes() => Assert.Equal(4, 2 + 2);
    [Fact] public void Upper_Passes() => Assert.Equal("ABC", "abc".ToUpperInvariant());
    [Fact] public void Sum_Fails() => Assert.Equal(5, 2 + 2);
    [Fact] public void Text_Fails() => Assert.Equal("expected", "actual");
    [Fact(Skip = "fixture skip")] public void Skipped_Test() { }
}

public class SlowTests
{
    [Fact] public void Sleeps_Long() => Thread.Sleep(TimeSpan.FromSeconds(90));
}

public class HugeTests
{
    [Fact]
    public void Huge_Failure()
    {
        var sb = new StringBuilder();
        for (var i = 0; i < 20000; i++) sb.Append("fixture line ").Append(i).Append(" padding padding padding padding\n");
        throw new InvalidOperationException(sb.ToString());
    }
}
