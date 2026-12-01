using System.Text;
using NUnit.Framework;

namespace FixtureTests;

[TestFixture]
public class BasicTests
{
    [Test] public void Adds_Passes() => Assert.That(2 + 2, Is.EqualTo(4));
    [Test] public void Upper_Passes() => Assert.That("abc".ToUpperInvariant(), Is.EqualTo("ABC"));
    [Test] public void Sum_Fails() => Assert.That(2 + 2, Is.EqualTo(5));
    [Test] public void Text_Fails() => Assert.That("actual", Is.EqualTo("expected"));
    [Test, Ignore("fixture skip")] public void Skipped_Test() { }
}

[TestFixture]
public class SlowTests
{
    [Test] public void Sleeps_Long() => Thread.Sleep(TimeSpan.FromSeconds(90));
}

[TestFixture]
public class HugeTests
{
    [Test]
    public void Huge_Failure()
    {
        var sb = new StringBuilder();
        for (var i = 0; i < 20000; i++) sb.Append("fixture line ").Append(i).Append(" padding padding padding padding\n");
        throw new InvalidOperationException(sb.ToString());
    }
}
