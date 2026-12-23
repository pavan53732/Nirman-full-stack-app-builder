using System.Collections.Concurrent;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Nirman.App.Presentation;

namespace Nirman.App.Controls;

/// <summary>
/// Chooses the template for one chat item. The conversation itself stays a flat
/// sequence of durable turns, so the selector is the only place that maps an item
/// to the shape that renders it:
///
/// <list type="bullet">
/// <item><description>A <see cref="ChatTurn"/> of kind USER, ASSISTANT, SYSTEM, APPROVAL, or ERROR
/// goes to its own template; an approval turn with a card goes to the card.</description></item>
/// <item><description>An <see cref="ActionCenterCard"/> goes to the card template.</description></item>
/// <item><description>Any other item is classified by its type name: a type whose name contains
/// <c>ChangeImpact</c>, <c>Gradle</c>, <c>Phase</c>, <c>Diff</c>, <c>Code</c>, <c>Artifact</c>,
/// <c>Skeleton</c>, or <c>Empty</c> receives the matching template, so a card view model needs no
/// base type to participate.</description></item>
/// </list>
///
/// Every template is optional. A missing template falls through to the assistant
/// template and finally to the user template, so a half-wired surface renders
/// readable text instead of an unrendered object.
/// </summary>
public sealed class ChatTurnTemplateSelector : DataTemplateSelector
{
    private static readonly ConcurrentDictionary<Type, string> Classified = new();

    /// <summary>The template for a user turn.</summary>
    public DataTemplate? UserTemplate { get; set; }

    /// <summary>The template for an assistant turn.</summary>
    public DataTemplate? AssistantTemplate { get; set; }

    /// <summary>The template for a runtime or supervisor notice.</summary>
    public DataTemplate? SystemTemplate { get; set; }

    /// <summary>The template for a typed failure.</summary>
    public DataTemplate? ErrorTemplate { get; set; }

    /// <summary>The template for a decision card.</summary>
    public DataTemplate? ActionCenterCardTemplate { get; set; }

    /// <summary>The template for a committed change impact report.</summary>
    public DataTemplate? ChangeImpactReportTemplate { get; set; }

    /// <summary>The template for the Gradle phase timeline.</summary>
    public DataTemplate? GradlePhaseTemplate { get; set; }

    /// <summary>The template for an inline diff.</summary>
    public DataTemplate? InlineDiffTemplate { get; set; }

    /// <summary>The template for a read-only code viewer.</summary>
    public DataTemplate? CodeViewerTemplate { get; set; }

    /// <summary>The template for an artifact card.</summary>
    public DataTemplate? ApkArtifactTemplate { get; set; }

    /// <summary>The template for an empty state.</summary>
    public DataTemplate? EmptyStateTemplate { get; set; }

    /// <summary>The template for a loading skeleton.</summary>
    public DataTemplate? SkeletonTemplate { get; set; }

    /// <summary>
    /// The named shape an item renders as: <c>user</c>, <c>assistant</c>, <c>system</c>,
    /// <c>error</c>, <c>actionCenterCard</c>, <c>changeImpactReport</c>, <c>gradlePhase</c>,
    /// <c>inlineDiff</c>, <c>codeViewer</c>, <c>apkArtifact</c>, <c>skeleton</c>,
    /// <c>empty</c>, or <c>unknown</c>.
    /// </summary>
    /// <param name="item">The item about to be rendered.</param>
    /// <returns>The shape key.</returns>
    public static string ShapeFor(object? item) => item switch
    {
        null => "empty",
        ChatTurn turn => turn.Kind switch
        {
            ChatTurn.UserKind => "user",
            ChatTurn.ApprovalKind => turn.Approval is null ? "assistant" : "actionCenterCard",
            ChatTurn.ErrorKind => "error",
            ChatTurn.SystemKind => "system",
            _ => "assistant",
        },
        ActionCenterCard => "actionCenterCard",
        _ => Classified.GetOrAdd(item.GetType(), Classify),
    };

    /// <summary>Selects the template for one item.</summary>
    /// <param name="item">The item about to be rendered.</param>
    /// <returns>The template that renders it.</returns>
    protected override DataTemplate? SelectTemplateCore(object item) => TemplateFor(ShapeFor(item));

    /// <summary>Selects the template for one item inside a container.</summary>
    /// <param name="item">The item about to be rendered.</param>
    /// <param name="container">The container that will host the template.</param>
    /// <returns>The template that renders it.</returns>
    protected override DataTemplate? SelectTemplateCore(object item, DependencyObject container) =>
        TemplateFor(ShapeFor(item));

    /// <summary>
    /// The template registered for a shape key, falling back to the assistant
    /// template and then the user template.
    /// </summary>
    /// <param name="shape">A shape key from <see cref="ShapeFor"/>.</param>
    /// <returns>The template, or null when none is registered.</returns>
    public DataTemplate? TemplateFor(string shape)
    {
        ArgumentNullException.ThrowIfNull(shape);

        var exact = shape switch
        {
            "user" => UserTemplate,
            "assistant" => AssistantTemplate,
            "system" => SystemTemplate,
            "error" => ErrorTemplate,
            "actionCenterCard" => ActionCenterCardTemplate,
            "changeImpactReport" => ChangeImpactReportTemplate,
            "gradlePhase" => GradlePhaseTemplate,
            "inlineDiff" => InlineDiffTemplate,
            "codeViewer" => CodeViewerTemplate,
            "apkArtifact" => ApkArtifactTemplate,
            "skeleton" => SkeletonTemplate,
            "empty" => EmptyStateTemplate,
            _ => null,
        };

        return exact ?? AssistantTemplate ?? UserTemplate;
    }

    private static string Classify(Type type)
    {
        var name = type.Name;
        if (Contains(name, "ChangeImpact"))
        {
            return "changeImpactReport";
        }

        if (Contains(name, "Gradle") || Contains(name, "Phase"))
        {
            return "gradlePhase";
        }

        if (Contains(name, "Diff"))
        {
            return "inlineDiff";
        }

        if (Contains(name, "Artifact") || Contains(name, "Apk"))
        {
            return "apkArtifact";
        }

        if (Contains(name, "Skeleton"))
        {
            return "skeleton";
        }

        if (Contains(name, "Empty") || Contains(name, "Wireframe"))
        {
            return "empty";
        }

        return Contains(name, "Code") || Contains(name, "Source") || Contains(name, "Editor")
            ? "codeViewer"
            : "assistant";
    }

    private static bool Contains(string name, string token) =>
        name.Contains(token, StringComparison.OrdinalIgnoreCase);
}
