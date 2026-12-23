using Nirman.App.Presentation;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// Workspace presentation: the file tree region, the six-region catalog, the
/// command-surface grouping, and the local view preferences.
/// </summary>
public sealed class WorkspaceProjectionTests
{
    private static readonly string Root = Path.GetFullPath(Path.Combine("fixtures", "workspace"));

    [Fact]
    public void The_file_tree_groups_paths_under_the_workspace_root()
    {
        var nodes = FileTreeProjection.Build(
            Root,
            [
                Path.Combine(Root, "src", "Main.kt"),
                Path.Combine(Root, "src", "ui", "Screen.kt"),
                Path.Combine(Root, "build.gradle"),
            ],
            out var problems);

        Assert.Empty(problems);
        Assert.Equal(new[] { "src", "build.gradle" }, nodes.Select(node => node.Name));
        Assert.True(nodes[0].IsDirectory);
        Assert.False(nodes[1].IsDirectory);
        Assert.Equal(new[] { "ui", "Main.kt" }, nodes[0].Children.Select(node => node.Name));
        Assert.Equal("Folder", nodes[0].KindLabel);
        Assert.Equal("File", nodes[1].KindLabel);
    }

    [Fact]
    public void A_duplicate_path_is_reported_and_kept_once()
    {
        var path = Path.Combine(Root, "src", "Main.kt");

        var nodes = FileTreeProjection.Build(Root, [path, path], out var problems);

        Assert.Contains(problems, problem => problem.Contains("more than once", StringComparison.Ordinal));
        Assert.Single(nodes);
    }

    [Fact]
    public void A_path_outside_the_workspace_is_not_shown()
    {
        var outside = Path.GetFullPath(Path.Combine("elsewhere", "secret.txt"));

        var nodes = FileTreeProjection.Build(Root, [outside], out var problems);

        Assert.Empty(nodes);
        Assert.Contains(problems, problem => problem.Contains("outside the workspace", StringComparison.Ordinal));
    }

    [Fact]
    public void Filtering_keeps_every_ancestor_of_a_match()
    {
        var nodes = FileTreeProjection.Build(
            Root,
            [Path.Combine(Root, "src", "ui", "Screen.kt"), Path.Combine(Root, "build.gradle")],
            out _);

        var filtered = FileTreeProjection.Filter(nodes, "screen");

        var src = Assert.Single(filtered);
        Assert.Equal("src", src.Name);
        var ui = Assert.Single(src.Children);
        Assert.Equal("ui", ui.Name);
        Assert.Single(ui.Children);
    }

    [Fact]
    public void A_blank_filter_keeps_the_whole_tree()
    {
        var nodes = FileTreeProjection.Build(Root, [Path.Combine(Root, "a.txt")], out _);

        Assert.Same(nodes, FileTreeProjection.Filter(nodes, "  "));
    }

    [Fact]
    public void Flattening_descends_only_into_expanded_directories()
    {
        var nodes = FileTreeProjection.Build(
            Root,
            [Path.Combine(Root, "src", "Main.kt"), Path.Combine(Root, "build.gradle")],
            out _);

        var collapsed = FileTreeProjection.Flatten(nodes, new HashSet<string>(StringComparer.OrdinalIgnoreCase));
        Assert.Equal(new[] { "src", "build.gradle" }, collapsed.Select(row => row.Node.Name));

        var expanded = FileTreeProjection.Flatten(
            nodes,
            new HashSet<string>(StringComparer.OrdinalIgnoreCase) { nodes[0].Path });
        Assert.Equal(new[] { "src", "Main.kt", "build.gradle" }, expanded.Select(row => row.Node.Name));
        Assert.Equal(new[] { 0, 1, 0 }, expanded.Select(row => row.Depth));
    }

    [Fact]
    public void The_workspace_has_all_six_regions_with_unique_identities()
    {
        var regions = WorkspaceRegions.All;

        Assert.Equal(6, regions.Count);
        Assert.Equal(6, regions.Select(region => region.Id).Distinct(StringComparer.Ordinal).Count());
        foreach (var id in new[]
        {
            WorkspaceRegions.Chat, WorkspaceRegions.FileTree, WorkspaceRegions.Editor,
            WorkspaceRegions.Preview, WorkspaceRegions.Tasks, WorkspaceRegions.Logs,
        })
        {
            Assert.NotNull(WorkspaceRegions.ById(id));
        }

        Assert.All(regions, region =>
        {
            Assert.False(string.IsNullOrWhiteSpace(region.Title));
            Assert.False(string.IsNullOrWhiteSpace(region.AccessibleName));
            Assert.False(string.IsNullOrWhiteSpace(region.Purpose));
            Assert.False(string.IsNullOrWhiteSpace(region.RequiredProjection));
        });
    }

    [Fact]
    public void The_preview_is_the_only_primary_region()
    {
        var primary = Assert.Single(WorkspaceRegions.All, region => region.IsPrimary);
        Assert.Equal(WorkspaceRegions.Preview, primary.Id);
    }

    [Fact]
    public void Every_canonical_command_kind_belongs_to_exactly_one_surface()
    {
        Assert.Empty(CommandSurfaceCatalog.Validate());
        foreach (var kind in IpcContract.CommandKinds)
        {
            var surface = CommandSurfaceCatalog.ForCommand(kind);
            Assert.NotNull(surface);
            Assert.Equal(1, CommandSurfaceCatalog.Surfaces.Count(candidate =>
                candidate.CommandKinds.Contains(kind, StringComparer.Ordinal)));
        }

        Assert.Equal(30, IpcContract.CommandKinds.Count);
        Assert.Equal(30, CommandSurfaceCatalog.Surfaces.Sum(surface => surface.CommandKinds.Count));
        Assert.Null(CommandSurfaceCatalog.ForCommand("adb.install"));
    }

    [Fact]
    public void Preferences_round_trip_and_invalid_values_fall_back()
    {
        var stored = new UiPreferences("DARK", "WARNING", ExpandTaskGraphByDefault: false).Serialize();

        var parsed = UiPreferences.Parse(stored);

        Assert.Equal("DARK", parsed.Theme);
        Assert.Equal("WARNING", parsed.LogLevelFilter);
        Assert.False(parsed.ExpandTaskGraphByDefault);
        Assert.Equal(UiPreferences.Default, UiPreferences.Parse(null));
        Assert.Equal(UiPreferences.Default, UiPreferences.Parse("not json"));
        Assert.Equal("SYSTEM", UiPreferences.Parse("""{"theme":"NEON"}""").Theme);
        Assert.Equal("INFO", UiPreferences.Parse("""{"logLevelFilter":"nonsense"}""").LogLevelFilter);
    }
}
