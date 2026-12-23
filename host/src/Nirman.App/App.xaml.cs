using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nirman.App.Helpers;

namespace Nirman.App;

/// <summary>
/// The WinUI 3 application object. It owns presentation state only; no
/// authoritative task, evidence, or artifact state lives here (AGENTS.md §8).
///
/// Startup is treated as fallible: a failure while building the shell is shown
/// in a plain fallback window instead of a silent exit, and an unhandled
/// exception is marshaled to the shell window's error bar so a fault is always
/// visible to the user and never swallowed on the reporting thread.
/// </summary>
public partial class App : Application
{
    /// <summary>The single shell window, used to parent native pickers.</summary>
    public static Window? MainWindow { get; private set; }

    /// <summary>Initializes the application and loads its resources.</summary>
    public App()
    {
        InitializeComponent();
        UnhandledException += OnUnhandledException;
    }

    /// <inheritdoc />
    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        try
        {
            var window = new MainWindow();
            // Assigned before Activate so a failure inside Activate still has a
            // window to report through, and so a later fault has somewhere to go.
            MainWindow = window;
            window.Activate();
            window.ApplyInitialWindowSize();
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            ShowStartupFailure(ex);
        }
    }

    /// <summary>
    /// Reports an unhandled exception in the shell's error bar. The event is
    /// marshaled through the window's dispatcher because it can be raised on a
    /// worker thread; if no window or dispatcher can show it, the exception is
    /// left unhandled so the process fails visibly instead of hiding a fault.
    /// </summary>
    private void OnUnhandledException(object sender, Microsoft.UI.Xaml.UnhandledExceptionEventArgs e)
    {
        var message = e.Exception?.Message;
        if (string.IsNullOrWhiteSpace(message))
        {
            message = "The application hit an unexpected error.";
        }

        if (MainWindow is not MainWindow shell)
        {
            return;
        }

        var queue = shell.DispatcherQueue;
        if (queue is null)
        {
            return;
        }

        e.Handled = true;
        if (!queue.TryEnqueue(DispatcherQueuePriority.High, () => shell.ReportError(message)))
        {
            // The window is closing and nothing can show the fault.
            e.Handled = false;
        }
    }

    /// <summary>
    /// Shows a minimal window that states what failed. It is deliberately built
    /// from stock controls so it cannot fail the same way the shell did.
    /// </summary>
    /// <param name="exception">The startup failure.</param>
    private static void ShowStartupFailure(Exception exception)
    {
        ArgumentNullException.ThrowIfNull(exception);
        MainWindow = null;

        var headline = new TextBlock
        {
            Text = "Nirman could not open its main window.",
            TextWrapping = TextWrapping.Wrap,
            FontSize = 18,
            FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
        };

        var detail = new TextBlock
        {
            Text = exception.Message,
            TextWrapping = TextWrapping.Wrap,
            FontSize = 13,
        };

        var guidance = new TextBlock
        {
            Text = "Close this window and start Nirman again. If it keeps failing, "
                + "reinstall the application from its Windows App Installer package.",
            TextWrapping = TextWrapping.Wrap,
            FontSize = 13,
        };

        if (ThemeBrushResolver.TryGetBrush("NirmanTextSecondaryBrush", headline, out var secondary))
        {
            guidance.Foreground = secondary;
        }

        var panel = new StackPanel { Spacing = 12, Padding = new Thickness(24), MaxWidth = 640 };
        panel.Children.Add(headline);
        panel.Children.Add(detail);
        panel.Children.Add(guidance);

        var scroller = new ScrollViewer
        {
            Content = panel,
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Top,
        };

        var window = new Window { Title = "Nirman could not start", Content = scroller };
        MainWindow = window;
        window.Activate();
    }
}
