namespace Nirman.App.Views;

/// <summary>How much operational detail the workspace reveals (calm, inspect, developer).</summary>
public enum WorkspaceDisclosure
{
    /// <summary>The essential surface: chat, preview, and the one primary action.</summary>
    Calm,

    /// <summary>Adds logs, continuity dimensions, and supporting detail.</summary>
    Inspect,

    /// <summary>Adds every diagnostic this build can show without private reasoning.</summary>
    Developer,
}

/// <summary>Which rail view a tree belongs to.</summary>
public enum WorkspaceRailMode
{
    /// <summary>The workspace file tree.</summary>
    Files,

    /// <summary>The durable task list with its event-driven states.</summary>
    Tasks,

    /// <summary>The checkpoint view.</summary>
    Checkpoints,
}

/// <summary>
/// One row of the left rail's native tree. It is a display record: a file path
/// the workspace listed, a task the supervisor projected, or a checkpoint. It
/// carries no authority and no state of its own.
/// </summary>
/// <param name="NodeId">Stable identity: the path, the task id, or the checkpoint id.</param>
/// <param name="Title">The visible label.</param>
/// <param name="Meta">The secondary text: a state token, a revision, or a size.</param>
/// <param name="Glyph">The Segoe Fluent glyph.</param>
/// <param name="AccessibleName">The full name a screen reader announces.</param>
/// <param name="Kind">What selecting the row means.</param>
public sealed record WorkspaceTreeItem(
    string NodeId,
    string Title,
    string Meta,
    string Glyph,
    string AccessibleName,
    WorkspaceRailMode Kind);

/// <summary>What a rail selection asks the page to do.</summary>
public enum WorkspaceRailAction
{
    /// <summary>Nothing to open for this row.</summary>
    None,

    /// <summary>Open a file in the read-only viewer.</summary>
    OpenFile,

    /// <summary>Select a task.</summary>
    SelectTask,
}
