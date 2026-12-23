using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Nirman.App.Helpers;
using Nirman.App.Presentation;

namespace Nirman.App.Views;

/// <summary>
/// A read-only code and diff surface: tabular line numbers, a find that reports
/// its match count, and a visible warning for files that can hold credentials
/// (build spec §4.5, §9.2). It renders text it is handed and reads no file.
/// </summary>
public sealed partial class WorkspaceCodeViewer : UserControl
{
    private const int MaxRenderedLines = 1500;
    private const int MaxRenderedCharactersPerLine = 400;

    private static readonly string[] CredentialFileNames =
        ["key.properties", "secrets.properties", "local.properties"];

    private static readonly string[] CredentialFileExtensions =
        [".jks", ".keystore", ".env", ".p12", ".pfx"];

    private readonly List<string> _lines = [];
    private readonly List<int> _matches = [];
    private int _matchIndex = -1;

    /// <summary>Creates an empty viewer.</summary>
    public WorkspaceCodeViewer()
    {
        InitializeComponent();
    }

    /// <summary>Shows an explicit empty state.</summary>
    /// <param name="title">The headline.</param>
    /// <param name="detail">The explanation.</param>
    public void ShowEmpty(string title, string detail)
    {
        _lines.Clear();
        _matches.Clear();
        _matchIndex = -1;
        LineStack.Children.Clear();
        PathText.Text = title;
        MetaText.Text = string.Empty;
        WarningBanner.Visibility = Visibility.Collapsed;
        EmptyText.Text = detail;
        EmptyText.Visibility = Visibility.Visible;
        FindCountText.Text = "No matches";
        AutomationProperties.SetName(this, "File viewer: " + title + ". " + detail);
    }

    /// <summary>Shows one file's text with line numbers.</summary>
    /// <param name="path">The file path, shown as the viewer heading.</param>
    /// <param name="text">The file text, already bounded by the caller.</param>
    public void ShowFile(string path, string text)
    {
        ArgumentNullException.ThrowIfNull(path);
        ArgumentNullException.ThrowIfNull(text);
        Render(path, text, isDiff: false);
        UpdateCredentialBanner(path);
    }

    /// <summary>Shows a unified diff with per-line markers.</summary>
    /// <param name="title">The heading, usually the changed file.</param>
    /// <param name="diff">The unified diff text.</param>
    public void ShowDiff(string title, string diff)
    {
        ArgumentNullException.ThrowIfNull(title);
        ArgumentNullException.ThrowIfNull(diff);
        Render(title, diff, isDiff: true);
        WarningBanner.Visibility = Visibility.Collapsed;
    }

    /// <summary>Moves keyboard focus to the find box.</summary>
    public void FocusFind() => FindBox.Focus(FocusState.Programmatic);

    private void Render(string path, string text, bool isDiff)
    {
        _lines.Clear();
        _matches.Clear();
        _matchIndex = -1;
        LineStack.Children.Clear();

        var raw = text.Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n');
        var split = raw.Split('\n');
        var truncated = split.Length > MaxRenderedLines;
        for (var index = 0; index < Math.Min(split.Length, MaxRenderedLines); index++)
        {
            var line = split[index];
            _lines.Add(line.Length <= MaxRenderedCharactersPerLine
                ? line
                : line[..MaxRenderedCharactersPerLine]);
        }

        PathText.Text = path;
        MetaText.Text = isDiff
            ? $"diff, {_lines.Count.ToString("N0", CultureInfo.InvariantCulture)} lines"
            : $"{_lines.Count.ToString("N0", CultureInfo.InvariantCulture)} lines, read-only";
        EmptyText.Visibility = Visibility.Collapsed;

        for (var index = 0; index < _lines.Count; index++)
        {
            LineStack.Children.Add(BuildLine(index, _lines[index], isDiff));
        }

        if (truncated)
        {
            LineStack.Children.Add(new TextBlock
            {
                Text = $"The file continues past {MaxRenderedLines.ToString("N0", CultureInfo.InvariantCulture)} lines and is not rendered further.",
                Style = ResolveStyle("NirmanCaptionStyle"),
                Margin = new Thickness(48, 8, 0, 0),
                TextWrapping = TextWrapping.Wrap,
            });
        }

        FindBox.Text = string.Empty;
        FindCountText.Text = "No matches";
        AutomationProperties.SetName(this, "File viewer: " + path + ", " + MetaText.Text);
        UpdateFindMatches();
    }

    private void UpdateCredentialBanner(string path)
    {
        var name = System.IO.Path.GetFileName(path);
        var extension = System.IO.Path.GetExtension(path);
        var isCredentialFile = name.StartsWith(".env", StringComparison.OrdinalIgnoreCase)
            || CredentialFileNames.Contains(name, StringComparer.OrdinalIgnoreCase)
            || CredentialFileExtensions.Contains(extension, StringComparer.OrdinalIgnoreCase)
            || FileIconHelper.RequiresCredentialMasking(path);
        WarningBanner.Visibility = isCredentialFile ? Visibility.Visible : Visibility.Collapsed;
        WarningText.Text = isCredentialFile
            ? "This file can hold credentials or signing material. Its content is shown on this machine only and is never sent to the AI provider."
            : string.Empty;
        AutomationProperties.SetHelpText(this, WarningText.Text);
        RefreshLineHighlighting();
    }

    private Grid BuildLine(int index, string text, bool isDiff)
    {
        var row = new Grid
        {
            ColumnSpacing = 12,
            Height = 18,
        };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(52) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var number = new TextBlock
        {
            Text = (index + 1).ToString(CultureInfo.InvariantCulture),
            Style = ResolveStyle("NirmanMonoMetaStyle"),
            TextAlignment = TextAlignment.Right,
            VerticalAlignment = VerticalAlignment.Center,
        };
        row.Children.Add(number);

        var code = new TextBlock
        {
            Text = text.Length == 0 ? " " : text,
            Style = ResolveStyle("NirmanMonoStyle"),
            TextWrapping = TextWrapping.NoWrap,
            IsTextSelectionEnabled = true,
            VerticalAlignment = VerticalAlignment.Center,
        };
        if (isDiff)
        {
            code.Foreground = ResolveBrush(DiffBrushFor(text));
        }

        Grid.SetColumn(code, 1);
        row.Children.Add(code);

        if (IsProtectedLine(text))
        {
            row.Background = ResolveBrush("NirmanWarningBgBrush");
        }

        return row;
    }

    private static string DiffBrushFor(string text) => text.StartsWith('+') && !text.StartsWith("+++", StringComparison.Ordinal)
        ? "NirmanDiffAddedFgBrush"
        : text.StartsWith('-') && !text.StartsWith("---", StringComparison.Ordinal)
            ? "NirmanDiffRemovedFgBrush"
            : text.StartsWith("@@", StringComparison.Ordinal)
                ? "NirmanInfoFgBrush"
                : "NirmanTextPrimaryBrush";

    private static bool IsProtectedLine(string text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return false;
        }

        var trimmed = text.TrimStart();
        return (trimmed.StartsWith("KEY", StringComparison.OrdinalIgnoreCase)
                && trimmed.Contains('=', StringComparison.Ordinal))
            || (trimmed.Contains('=', StringComparison.Ordinal)
                && SecretMaterialScanner.Contains(text));
    }

    private void OnFindTextChanged(object sender, TextChangedEventArgs args) => UpdateFindMatches();

    private void OnFindNextClicked(object sender, RoutedEventArgs args) => MoveToNextMatch();

    private void UpdateFindMatches()
    {
        _matches.Clear();
        _matchIndex = -1;
        var query = FindBox.Text;
        if (!string.IsNullOrWhiteSpace(query))
        {
            for (var index = 0; index < _lines.Count; index++)
            {
                if (_lines[index].Contains(query.Trim(), StringComparison.OrdinalIgnoreCase))
                {
                    _matches.Add(index);
                }
            }
        }

        FindCountText.Text = _matches.Count == 0
            ? "No matches"
            : _matches.Count.ToString(CultureInfo.InvariantCulture) + " matches";
        FindNextButton.IsEnabled = _matches.Count > 0;
        RefreshLineHighlighting();
    }

    private void MoveToNextMatch()
    {
        if (_matches.Count == 0)
        {
            return;
        }

        _matchIndex = (_matchIndex + 1) % _matches.Count;
        FindCountText.Text = $"{(_matchIndex + 1).ToString(CultureInfo.InvariantCulture)} of {_matches.Count.ToString(CultureInfo.InvariantCulture)}";
        RefreshLineHighlighting();
        var lineIndex = _matches[_matchIndex];
        if (lineIndex < LineStack.Children.Count)
        {
            LineStack.Children[lineIndex].StartBringIntoView();
        }
    }

    /// <summary>
    /// Applies the find and protected-zone highlighting without rebuilding the
    /// lines, so typing in the find box never re-renders the file.
    /// </summary>
    private void RefreshLineHighlighting()
    {
        for (var index = 0; index < Math.Min(_lines.Count, LineStack.Children.Count); index++)
        {
            if (LineStack.Children[index] is not Grid row)
            {
                continue;
            }

            row.Background = index == (_matchIndex >= 0 && _matchIndex < _matches.Count ? _matches[_matchIndex] : -1)
                ? ResolveBrush("NirmanAccentSubtleBgBrush")
                : _matches.Contains(index)
                    ? ResolveBrush("NirmanAccentSubtleBgBrush")
                    : IsProtectedLine(_lines[index])
                        ? ResolveBrush("NirmanWarningBgBrush")
                        : null;
        }
    }

    private Brush? ResolveBrush(string key) =>
        ThemeBrushResolver.TryGetBrush(key, this, out var brush) ? brush : null;

    private static Style? ResolveStyle(string key) =>
        Application.Current is { } application
        && application.Resources.TryGetValue(key, out var style)
        && style is Style resolved
            ? resolved
            : null;
}
