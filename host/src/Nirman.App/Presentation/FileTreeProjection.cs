namespace Nirman.App.Presentation;

/// <summary>
/// One node of the workspace file tree. The tree is a read-only presentation of
/// paths the workspace reported; it holds no file content and cannot write.
/// </summary>
/// <param name="Path">The full path from the workspace root.</param>
/// <param name="Name">The last path segment.</param>
/// <param name="IsDirectory">Whether the entry is a directory.</param>
/// <param name="Children">Child entries, directories first then files, each ordered by name.</param>
public sealed record FileTreeNode(
    string Path,
    string Name,
    bool IsDirectory,
    IReadOnlyList<FileTreeNode> Children)
{
    /// <summary>A text label that names the kind, so it is never shown by icon alone.</summary>
    public string KindLabel => IsDirectory ? "Folder" : "File";
}

/// <summary>One flat row of the visible file tree.</summary>
/// <param name="Node">The entry.</param>
/// <param name="Depth">Nesting depth.</param>
/// <param name="HasChildren">Whether it has visible children.</param>
/// <param name="IsExpanded">Whether its children are shown.</param>
public sealed record FileTreeRow(FileTreeNode Node, int Depth, bool HasChildren, bool IsExpanded);

/// <summary>
/// Builds the workspace file tree region from the paths a workspace listed and
/// filters it by a search query. It never reads or writes a file itself; the
/// page supplies the listing and the projection only arranges it.
/// </summary>
public static class FileTreeProjection
{
    private static readonly char[] PathSeparators =
        [System.IO.Path.DirectorySeparatorChar, System.IO.Path.AltDirectorySeparatorChar];

    /// <summary>
    /// Builds the tree from full paths. A path that is empty, rooted outside a
    /// common base, or duplicated is reported and skipped.
    /// </summary>
    /// <param name="rootPath">The workspace root; only entries below it are shown.</param>
    /// <param name="paths">The listed paths.</param>
    /// <param name="problems">Structural problems found while building.</param>
    /// <returns>The root entries, directories first.</returns>
    public static IReadOnlyList<FileTreeNode> Build(
        string rootPath,
        IEnumerable<string> paths,
        out IReadOnlyList<string> problems)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(rootPath);
        ArgumentNullException.ThrowIfNull(paths);
        var root = System.IO.Path.GetFullPath(rootPath);
        var rootPrefix = root.EndsWith(System.IO.Path.DirectorySeparatorChar)
            ? root
            : root + System.IO.Path.DirectorySeparatorChar;
        var found = new List<string>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var roots = new Dictionary<string, MutableNode>(StringComparer.OrdinalIgnoreCase);

        foreach (var raw in paths)
        {
            if (string.IsNullOrWhiteSpace(raw))
            {
                found.Add("A listed path was empty.");
                continue;
            }

            string path;
            try
            {
                path = System.IO.Path.GetFullPath(raw);
            }
            catch (ArgumentException)
            {
                found.Add($"A listed path was not valid: '{raw}'.");
                continue;
            }

            if (string.Equals(path, root, StringComparison.OrdinalIgnoreCase))
            {
                continue;
            }

            if (!path.StartsWith(rootPrefix, StringComparison.OrdinalIgnoreCase))
            {
                found.Add($"The path '{path}' is outside the workspace root and is not shown.");
                continue;
            }

            if (!seen.Add(path))
            {
                found.Add($"The path '{path}' was listed more than once; the first is kept.");
                continue;
            }

            var relative = path[rootPrefix.Length..];
            var segments = relative.Split(PathSeparators, StringSplitOptions.RemoveEmptyEntries);
            if (segments.Length == 0)
            {
                continue;
            }

            var currentLevel = roots;
            var currentPath = root;
            for (var index = 0; index < segments.Length; index++)
            {
                var segment = segments[index];
                currentPath = System.IO.Path.Combine(currentPath, segment);
                if (!currentLevel.TryGetValue(segment, out var node))
                {
                    node = new MutableNode(currentPath, segment, isDirectory: index < segments.Length - 1);
                    currentLevel[segment] = node;
                }
                else if (index < segments.Length - 1)
                {
                    node.IsDirectory = true;
                }

                currentLevel = node.Children;
            }
        }

        problems = found;
        return ToImmutable(roots.Values);
    }

    /// <summary>
    /// Filters the tree by a case-insensitive query, keeping every ancestor of a
    /// matching entry so a match is always reachable.
    /// </summary>
    /// <param name="nodes">The tree roots.</param>
    /// <param name="query">The query; null or blank keeps everything.</param>
    /// <returns>The filtered roots.</returns>
    public static IReadOnlyList<FileTreeNode> Filter(IReadOnlyList<FileTreeNode> nodes, string? query)
    {
        ArgumentNullException.ThrowIfNull(nodes);
        if (string.IsNullOrWhiteSpace(query))
        {
            return nodes;
        }

        var trimmed = query.Trim();
        var filtered = new List<FileTreeNode>();
        foreach (var node in nodes)
        {
            if (FilterNode(node, trimmed) is { } kept)
            {
                filtered.Add(kept);
            }
        }

        return filtered;
    }

    /// <summary>
    /// Flattens the tree for an items control, descending only into expanded
    /// directories.
    /// </summary>
    /// <param name="nodes">The tree roots.</param>
    /// <param name="expanded">The directory paths that are expanded.</param>
    /// <returns>The visible rows in tree order.</returns>
    public static IReadOnlyList<FileTreeRow> Flatten(
        IReadOnlyList<FileTreeNode> nodes,
        IReadOnlySet<string> expanded)
    {
        ArgumentNullException.ThrowIfNull(nodes);
        ArgumentNullException.ThrowIfNull(expanded);
        var rows = new List<FileTreeRow>();
        AddRows(nodes, depth: 0, expanded, rows);
        return rows;
    }

    private static void AddRows(
        IReadOnlyList<FileTreeNode> nodes,
        int depth,
        IReadOnlySet<string> expanded,
        List<FileTreeRow> rows)
    {
        foreach (var node in nodes)
        {
            var isExpanded = node.IsDirectory && expanded.Contains(node.Path);
            rows.Add(new FileTreeRow(node, depth, node.Children.Count > 0, isExpanded));
            if (isExpanded)
            {
                AddRows(node.Children, depth + 1, expanded, rows);
            }
        }
    }

    private static FileTreeNode? FilterNode(FileTreeNode node, string query)
    {
        var children = new List<FileTreeNode>();
        foreach (var child in node.Children)
        {
            if (FilterNode(child, query) is { } kept)
            {
                children.Add(kept);
            }
        }

        var matches = node.Name.Contains(query, StringComparison.OrdinalIgnoreCase);
        if (!matches && children.Count == 0)
        {
            return null;
        }

        return node with { Children = children };
    }

    private static IReadOnlyList<FileTreeNode> ToImmutable(IEnumerable<MutableNode> nodes) =>
        [.. nodes
            .OrderBy(node => node.IsDirectory ? 0 : 1)
            .ThenBy(node => node.Name, StringComparer.OrdinalIgnoreCase)
            .ThenBy(node => node.Name, StringComparer.Ordinal)
            .Select(node => new FileTreeNode(
                node.Path, node.Name, node.IsDirectory, ToImmutable(node.Children.Values)))];

    private sealed class MutableNode(string path, string name, bool isDirectory)
    {
        public string Path { get; } = path;

        public string Name { get; } = name;

        public bool IsDirectory { get; set; } = isDirectory;

        public Dictionary<string, MutableNode> Children { get; } = new(StringComparer.OrdinalIgnoreCase);
    }
}
