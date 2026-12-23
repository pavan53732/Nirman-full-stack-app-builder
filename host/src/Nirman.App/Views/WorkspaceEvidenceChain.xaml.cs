using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Nirman.App.Controls;
using Nirman.App.Presentation;

namespace Nirman.App.Views;

/// <summary>
/// Renders the five-stage evidence chain with freshness and invalidation
/// reasons, in reading order, so the whole chain is traversable with a screen
/// reader (build spec §13.1, §37). Every stage is always present as a row: a
/// stage the supervisor has not recorded is shown as missing, never omitted.
/// </summary>
public sealed partial class WorkspaceEvidenceChain : UserControl
{
    /// <summary>Creates an empty chain that reports no projection.</summary>
    public WorkspaceEvidenceChain()
    {
        InitializeComponent();
        ShowEmpty("No evidence chain is projected by this build yet.");
    }

    /// <summary>
    /// Reports that nothing is projected, in the supervisor's plain terms.
    /// </summary>
    /// <param name="reason">Why there is no chain to show.</param>
    public void ShowEmpty(string reason)
    {
        SummaryText.Text = "Evidence: nothing projected";
        DetailText.Text = reason;
        StageStack.Children.Clear();
        ProblemStack.Children.Clear();
        foreach (var stage in EvidenceChainProjection.OrderedStages)
        {
            StageStack.Children.Add(BuildStageRow(stage, null));
        }

        AutomationProperties.SetName(this, "Evidence chain: no chain is projected.");
    }

    /// <summary>
    /// Renders a projected chain.
    /// </summary>
    /// <param name="view">The chain and whether it can support completion.</param>
    public void Render(EvidenceChainView view)
    {
        ArgumentNullException.ThrowIfNull(view);
        SummaryText.Text = view.CanSupportCompletion
            ? "Evidence chain: complete and current"
            : "Evidence chain: completion is not supported";
        DetailText.Text = view.CanSupportCompletion
            ? "Every stage is present, linked to the stage before it, and fresh."
            : "Blocking reason: " + (view.BlockingReason ?? "the chain is incomplete.");

        StageStack.Children.Clear();
        var byStage = view.Steps.ToDictionary(step => step.Stage);
        foreach (var stage in EvidenceChainProjection.OrderedStages)
        {
            StageStack.Children.Add(BuildStageRow(stage, byStage.GetValueOrDefault(stage)));
        }

        ProblemStack.Children.Clear();
        foreach (var problem in view.Problems)
        {
            ProblemStack.Children.Add(new TextBlock
            {
                Text = problem,
                Style = ResolveTextStyle("NirmanCaptionStyle"),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(4, 0, 0, 0),
            });
        }

        var named = string.Join(
            ". ",
            EvidenceChainProjection.OrderedStages.Select(stage =>
                byStage.TryGetValue(stage, out var step)
                    ? $"{stage}: {step.Freshness}"
                    : $"{stage}: not recorded"));
        AutomationProperties.SetName(this, "Evidence chain. " + named + ".");
        AutomationProperties.SetHelpText(this, SummaryText.Text + ". " + DetailText.Text);
    }

    private Border BuildStageRow(EvidenceChainStage stage, EvidenceChainStep? step)
    {
        var row = new Border
        {
            Padding = new Thickness(8, 6, 8, 6),
            Background = ResolveBrush("NirmanSurfaceL3Brush"),
            BorderBrush = ResolveBrush("NirmanHairlineSubtleBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(6),
        };

        var grid = new Grid { ColumnSpacing = 8 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(18) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var marker = new Rectangle
        {
            Width = 8,
            Height = 8,
            RadiusX = 4,
            RadiusY = 4,
            VerticalAlignment = VerticalAlignment.Center,
            Fill = ResolveBrush(step?.IsFresh == true ? "NirmanSuccessFgBrush" : "NirmanTextMutedBrush"),
        };
        grid.Children.Add(marker);

        var name = new TextBlock
        {
            Text = stage.ToString().ToUpperInvariant(),
            Style = ResolveTextStyle("NirmanMonoMetaStyle"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(name, 1);
        grid.Children.Add(name);

        var detail = new TextBlock
        {
            Text = step is null
                ? "Not recorded. This stage has not been projected, so nothing rests on it."
                : string.IsNullOrWhiteSpace(step.Summary)
                    ? step.TextLabel
                    : step.TextLabel + ": " + step.Summary,
            Style = ResolveTextStyle("NirmanCaptionStyle"),
            TextWrapping = TextWrapping.Wrap,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(detail, 2);
        grid.Children.Add(detail);

        var freshness = new StatePill
        {
            Tone = ToneFor(step),
            Token = step is null ? "MISSING" : step.Freshness,
            Subject = stage.ToString(),
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(freshness, 3);
        grid.Children.Add(freshness);

        var stack = new StackPanel { Spacing = 2 };
        stack.Children.Add(grid);
        if (step?.InvalidationReason is { Length: > 0 } invalidation)
        {
            stack.Children.Add(new TextBlock
            {
                Text = "Invalidated: " + invalidation,
                Style = ResolveTextStyle("NirmanCaptionStyle"),
                Foreground = ResolveBrush("NirmanErrorFgBrush"),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(26, 0, 0, 0),
            });
        }

        if (step is { Dependencies.Count: > 0 })
        {
            stack.Children.Add(new TextBlock
            {
                Text = "Depends on " + string.Join(", ", step.Dependencies),
                Style = ResolveTextStyle("NirmanMonoMetaStyle"),
                TextWrapping = TextWrapping.Wrap,
                Margin = new Thickness(26, 0, 0, 0),
            });
        }

        row.Child = stack;
        AutomationProperties.SetName(
            row,
            step is null
                ? $"{stage}: not recorded."
                : $"{stage}: {step.Freshness}. {step.Summary}."
                    + (step.InvalidationReason is { Length: > 0 } why ? $" Invalidated: {why}." : string.Empty));
        return row;
    }

    private static PillTone ToneFor(EvidenceChainStep? step) => step switch
    {
        null => PillTone.Warning,
        { IsFresh: true } => PillTone.Success,
        { InvalidationReason: { Length: > 0 } } => PillTone.Error,
        _ => PillTone.Warning,
    };

    private static Style? ResolveTextStyle(string key) =>
        Application.Current is { } application
        && application.Resources.TryGetValue(key, out var style)
        && style is Style resolved
            ? resolved
            : null;

    private Brush ResolveBrush(string key) =>
        Helpers.ThemeBrushResolver.TryGetBrush(key, this, out var brush)
            ? brush
            : new SolidColorBrush(Microsoft.UI.Colors.Transparent);
}
