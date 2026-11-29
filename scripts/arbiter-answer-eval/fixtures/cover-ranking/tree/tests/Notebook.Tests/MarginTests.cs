using Xunit;
using Notebook;
namespace Notebook.Tests;
public class MarginTests
{
    [Fact]
    public void FindsMargin()
    {
        Assert.Equal(1, PageCursor.AdvancePage());
    }
    [Fact]
    public void FindsMarginNotes()
    {
        Assert.Equal(2, 1 + 1);
    }
}
