using Xunit;
using Notebook;
namespace Notebook.Tests;
public class BookmarkTests
{
    [Fact]
    public void KeepsBookmark()
    {
        Assert.Equal(1, PageCursor.AdvancePage());
    }
    [Fact]
    public void RestoresPlace()
    {
        Assert.Equal(1, PageCursor.AdvancePage());
    }
}
