using Nirman.App.Controls;

namespace Nirman.App.Views;

/// <summary>
/// The loading and connection state one page states for itself. It owns nothing
/// but two view toggles: a skeleton while the page has no record yet, and a band
/// that says the values below are the last ones reported. No page needs to know
/// how either is drawn, and no page can claim a state the window did not observe.
/// </summary>
public sealed class PageSurfaceState
{
    private readonly PageLoadingSkeleton _loading;
    private readonly PageStateBand _band;
    private bool _isLoading = true;
    private PageConnectionState _connection = PageConnectionState.Connected;

    /// <summary>
    /// Creates the state owner for one page and shows its skeleton, so the page
    /// opens in its loading state rather than in a bare empty line.
    /// </summary>
    /// <param name="loading">The page's loading skeleton.</param>
    /// <param name="band">The page's own connection band.</param>
    public PageSurfaceState(PageLoadingSkeleton loading, PageStateBand band)
    {
        _loading = loading;
        _band = band;
        Render();
    }

    /// <summary>Whether the page is still assembling the record it displays.</summary>
    public bool IsLoading
    {
        get => _isLoading;
        set
        {
            if (_isLoading == value)
            {
                return;
            }

            _isLoading = value;
            Render();
        }
    }

    /// <summary>The connection condition this page states for itself.</summary>
    public PageConnectionState Connection
    {
        get => _connection;
        set
        {
            if (_connection.Matches(value))
            {
                return;
            }

            _connection = value;
            Render();
        }
    }

    private void Render()
    {
        _loading.IsActive = _isLoading;
        _band.State = _connection;
    }
}
