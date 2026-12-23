namespace Nirman.App.Presentation;

/// <summary>
/// One region of the project workspace surface. The region is a place to render
/// a supervisor projection; it owns no state of its own.
/// </summary>
/// <param name="Id">Stable region identity.</param>
/// <param name="Title">The visible heading.</param>
/// <param name="AccessibleName">The UI Automation name.</param>
/// <param name="Purpose">What the region is for.</param>
/// <param name="RequiredProjection">The projection kind the region renders.</param>
/// <param name="IsPrimary">Whether the region is the primary development surface.</param>
public sealed record WorkspaceRegion(
    string Id,
    string Title,
    string AccessibleName,
    string Purpose,
    string RequiredProjection,
    bool IsPrimary);

/// <summary>
/// The six workspace regions of the M1 shell and M35 unified execution surface:
/// chat, file tree, editor, preview, tasks, and logs. Every region renders a
/// supervisor-owned projection; none is a second state authority.
/// </summary>
public static class WorkspaceRegions
{
    /// <summary>The chat region.</summary>
    public const string Chat = "chat";

    /// <summary>The file tree region.</summary>
    public const string FileTree = "fileTree";

    /// <summary>The editor region.</summary>
    public const string Editor = "editor";

    /// <summary>The preview region.</summary>
    public const string Preview = "preview";

    /// <summary>The tasks region.</summary>
    public const string Tasks = "tasks";

    /// <summary>The logs region.</summary>
    public const string Logs = "logs";

    /// <summary>Every region, in reading order.</summary>
    public static IReadOnlyList<WorkspaceRegion> All { get; } =
    [
        new(Chat, "Chat", "Chat with Nirman", "Describe the Android app and follow the task.", "ConversationProjection", IsPrimary: false),
        new(FileTree, "Files", "Workspace file tree", "Browse the project workspace read-only.", "WorkspaceRevisionProjection", IsPrimary: false),
        new(Editor, "Editor", "File viewer", "Inspect a selected file without writing it.", "WorkspaceRevisionProjection", IsPrimary: false),
        new(Preview, "Preview", "Android preview", "See the running application's live preview.", "PreviewProjection", IsPrimary: true),
        new(Tasks, "Tasks", "Task graph and timeline", "Inspect the durable task graph and its timeline.", "TaskGraphProjection", IsPrimary: false),
        new(Logs, "Logs", "Activity and logs", "Read the bounded activity and log stream.", "EventStreamProjection", IsPrimary: false),
    ];

    /// <summary>The region with the given identity, or null.</summary>
    /// <param name="id">A region identity.</param>
    /// <returns>The region, or null.</returns>
    public static WorkspaceRegion? ById(string? id) =>
        id is null ? null : All.FirstOrDefault(region => string.Equals(region.Id, id, StringComparison.Ordinal));
}
