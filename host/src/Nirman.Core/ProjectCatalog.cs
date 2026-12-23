using System.Text.Json;
using System.Text.Json.Serialization;

namespace Nirman.Core;

/// <summary>
/// The recent-project catalog. It persists to a single JSON file under the
/// user's local application data directory, and every project directory holds a
/// <c>nirman-project.json</c> metadata file that names the project without any
/// secret material.
/// <para>
/// This is client-local presentation state, not control-plane domain state. The
/// frontend owns view preferences and the M1 shell work item assigns it
/// "project metadata storage without secrets" (nirman-milestones.md §4); build
/// spec §76.1 registers no project-creation command kind, and the authoritative
/// project row lives in the supervisor's SQLite ledger. The catalog therefore
/// writes only <c>%LOCALAPPDATA%\Nirman\catalog.json</c> and the user-chosen
/// project directory's metadata file, never supervisor-owned state; the
/// supervisor still owns every task, worker, artifact, evidence, and completion
/// decision (ADR-201).
/// </para>
/// </summary>
public sealed class ProjectCatalog
{
    /// <summary>Metadata file written inside each project directory.</summary>
    public const string MetadataFileName = "nirman-project.json";

    /// <summary>Catalog file name inside the catalog directory.</summary>
    public const string CatalogFileName = "catalog.json";

    private const int CatalogSchemaVersion = 1;

    private static readonly JsonSerializerOptions SerializerOptions = new()
    {
        WriteIndented = true,
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.Never,
    };

    private readonly string _catalogDirectory;
    private readonly List<ProjectRecord> _projects = [];

    private ProjectCatalog(string catalogDirectory)
    {
        _catalogDirectory = catalogDirectory;
    }

    /// <summary>Projects ordered by most recently opened first.</summary>
    public IReadOnlyList<ProjectRecord> Recent =>
        [.. _projects.OrderByDescending(p => p.LastOpenedAt)];

    /// <summary>The default catalog directory: <c>%LOCALAPPDATA%\Nirman</c>.</summary>
    public static string DefaultDirectory => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "Nirman");

    /// <summary>Load the catalog from <paramref name="catalogDirectory"/>, creating it when absent.</summary>
    /// <exception cref="InvalidDataException">
    /// The stored catalog is not valid JSON, so the recent-project list cannot be trusted.
    /// </exception>
    public static async Task<ProjectCatalog> LoadAsync(
        string catalogDirectory,
        CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(catalogDirectory);
        Directory.CreateDirectory(catalogDirectory);
        var catalog = new ProjectCatalog(catalogDirectory);
        var path = Path.Combine(catalogDirectory, CatalogFileName);
        if (!File.Exists(path))
        {
            return catalog;
        }

        try
        {
            await using var stream = File.OpenRead(path);
            var stored = await JsonSerializer.DeserializeAsync<StoredCatalog>(
                stream, SerializerOptions, cancellationToken).ConfigureAwait(false);
            if (stored?.Projects is not null)
            {
                catalog._projects.AddRange(stored.Projects);
            }
        }
        catch (JsonException ex)
        {
            throw new InvalidDataException(
                $"'{path}' is not a valid Nirman project catalog. Remove it to start with an empty recent-project list.",
                ex);
        }

        return catalog;
    }

    /// <summary>Create a project directory with its metadata file, then record it.</summary>
    /// <exception cref="ArgumentException">
    /// The name is not a usable folder name, or the folder already holds a Nirman project's metadata.
    /// </exception>
    public async Task<ProjectRecord> CreateAsync(
        string name,
        string parentDirectory,
        CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentException.ThrowIfNullOrWhiteSpace(parentDirectory);
        if (name.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
        {
            throw new ArgumentException("The project name contains a character that is not allowed in a folder name.", nameof(name));
        }

        Directory.CreateDirectory(parentDirectory);
        var root = Path.Combine(parentDirectory, name);
        if (File.Exists(Path.Combine(root, MetadataFileName)))
        {
            // Never overwrite another project's identity with a fresh one: the
            // metadata file is the project's durable id, and the catalog would
            // otherwise keep two entries for one folder.
            throw new ArgumentException(
                $"'{root}' already contains a Nirman project. Open it instead of creating it again.",
                nameof(name));
        }

        Directory.CreateDirectory(root);

        var now = DateTimeOffset.UtcNow;
        var record = new ProjectRecord(Guid.NewGuid().ToString("n"), name, Path.GetFullPath(root), now, now);
        await WriteMetadataAsync(record, cancellationToken).ConfigureAwait(false);
        await RecordAsync(record, cancellationToken).ConfigureAwait(false);
        return record;
    }

    /// <summary>Open an existing project directory and move it to the top of the list.</summary>
    /// <exception cref="InvalidDataException">
    /// The directory is not a Nirman project, or its metadata file is empty, malformed, or unnamed.
    /// </exception>
    public async Task<ProjectRecord> OpenAsync(
        string projectDirectory,
        CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectDirectory);
        var root = Path.GetFullPath(projectDirectory);
        var metadataPath = Path.Combine(root, MetadataFileName);
        if (!File.Exists(metadataPath))
        {
            throw new InvalidDataException($"'{root}' is not a Nirman project: {MetadataFileName} is missing.");
        }

        StoredProject stored;
        try
        {
            await using var stream = File.OpenRead(metadataPath);
            stored = await JsonSerializer.DeserializeAsync<StoredProject>(
                stream, SerializerOptions, cancellationToken).ConfigureAwait(false)
                ?? throw new InvalidDataException($"'{metadataPath}' is empty.");
        }
        catch (JsonException ex)
        {
            throw new InvalidDataException($"'{metadataPath}' is not valid project metadata.", ex);
        }

        if (string.IsNullOrWhiteSpace(stored.Id) || string.IsNullOrWhiteSpace(stored.Name))
        {
            throw new InvalidDataException($"'{metadataPath}' does not identify a project.");
        }

        var record = new ProjectRecord(
            stored.Id,
            stored.Name,
            root,
            stored.CreatedAt,
            DateTimeOffset.UtcNow);
        await RecordAsync(record, cancellationToken).ConfigureAwait(false);
        return record;
    }

    /// <summary>Forget a project without touching its files.</summary>
    public async Task RemoveAsync(string projectId, CancellationToken cancellationToken = default)
    {
        _projects.RemoveAll(p => p.Id == projectId);
        await SaveAsync(cancellationToken).ConfigureAwait(false);
    }

    /// <summary>Write the catalog to disk.</summary>
    public async Task SaveAsync(CancellationToken cancellationToken = default)
    {
        var path = Path.Combine(_catalogDirectory, CatalogFileName);
        await WriteJsonAsync(
            path,
            new StoredCatalog(CatalogSchemaVersion, _projects),
            cancellationToken).ConfigureAwait(false);
    }

    private async Task RecordAsync(ProjectRecord record, CancellationToken cancellationToken)
    {
        _projects.RemoveAll(p => p.Id == record.Id);
        _projects.Add(record);
        await SaveAsync(cancellationToken).ConfigureAwait(false);
    }

    private static Task WriteMetadataAsync(ProjectRecord record, CancellationToken cancellationToken) =>
        WriteJsonAsync(
            Path.Combine(record.RootPath, MetadataFileName),
            new StoredProject(CatalogSchemaVersion, record.Id, record.Name, record.CreatedAt),
            cancellationToken);

    /// <summary>
    /// Writes one JSON file through a sibling temporary file and a replacing
    /// move, so an interrupted write leaves the previous file intact instead of
    /// a truncated one.
    /// </summary>
    private static async Task WriteJsonAsync<T>(
        string path,
        T payload,
        CancellationToken cancellationToken)
    {
        var temporary = path + ".tmp";
        await using (var stream = File.Create(temporary))
        {
            await JsonSerializer.SerializeAsync(stream, payload, SerializerOptions, cancellationToken)
                .ConfigureAwait(false);
        }

        File.Move(temporary, path, overwrite: true);
    }

    private sealed record StoredCatalog(int SchemaVersion, List<ProjectRecord> Projects);

    private sealed record StoredProject(
        int SchemaVersion,
        string Id,
        string Name,
        DateTimeOffset CreatedAt);
}
