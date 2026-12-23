using Nirman.Core;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// M1 exit-gate coverage: a project can be created, reopened, listed, and
/// returned to after the catalog is reloaded from disk.
/// </summary>
public sealed class ProjectCatalogTests : IDisposable
{
    private readonly string _root = Path.Combine(
        Path.GetTempPath(),
        "nirman-host-tests",
        Guid.NewGuid().ToString("n"));

    private string CatalogDir => Path.Combine(_root, "catalog");

    private string ProjectsDir => Path.Combine(_root, "projects");

    public void Dispose()
    {
        if (Directory.Exists(_root))
        {
            Directory.Delete(_root, recursive: true);
        }
    }

    [Fact]
    public async Task Create_writes_metadata_and_lists_the_project()
    {
        var catalog = await ProjectCatalog.LoadAsync(CatalogDir);

        var project = await catalog.CreateAsync("Weather App", ProjectsDir);

        Assert.True(Directory.Exists(project.RootPath));
        Assert.True(File.Exists(Path.Combine(project.RootPath, ProjectCatalog.MetadataFileName)));
        Assert.Single(catalog.Recent);
        Assert.Equal("Weather App", catalog.Recent[0].Name);
    }

    [Fact]
    public async Task Reload_returns_to_the_same_project_list()
    {
        var first = await ProjectCatalog.LoadAsync(CatalogDir);
        var created = await first.CreateAsync("Notes", ProjectsDir);

        var second = await ProjectCatalog.LoadAsync(CatalogDir);

        Assert.Single(second.Recent);
        Assert.Equal(created.Id, second.Recent[0].Id);
        Assert.Equal(created.RootPath, second.Recent[0].RootPath);
    }

    [Fact]
    public async Task Open_reads_metadata_and_moves_the_project_to_the_top()
    {
        var catalog = await ProjectCatalog.LoadAsync(CatalogDir);
        var older = await catalog.CreateAsync("Older", ProjectsDir);
        await Task.Delay(10);
        await catalog.CreateAsync("Newer", ProjectsDir);

        var reopened = await catalog.OpenAsync(older.RootPath);

        Assert.Equal(older.Id, reopened.Id);
        Assert.Equal(older.Name, reopened.Name);
        Assert.Equal(older.Id, catalog.Recent[0].Id);
        Assert.Equal(2, catalog.Recent.Count);
    }

    [Fact]
    public async Task Open_rejects_a_folder_that_is_not_a_project()
    {
        var catalog = await ProjectCatalog.LoadAsync(CatalogDir);
        var plain = Path.Combine(ProjectsDir, "plain");
        Directory.CreateDirectory(plain);

        await Assert.ThrowsAsync<InvalidDataException>(() => catalog.OpenAsync(plain));
    }

    [Fact]
    public async Task Create_rejects_a_name_with_an_invalid_character()
    {
        var catalog = await ProjectCatalog.LoadAsync(CatalogDir);

        await Assert.ThrowsAsync<ArgumentException>(
            () => catalog.CreateAsync("bad:name", ProjectsDir));
    }

    [Fact]
    public async Task Project_metadata_holds_no_secret_material()
    {
        var catalog = await ProjectCatalog.LoadAsync(CatalogDir);
        var project = await catalog.CreateAsync("Secure", ProjectsDir);

        var text = await File.ReadAllTextAsync(
            Path.Combine(project.RootPath, ProjectCatalog.MetadataFileName));

        foreach (var forbidden in new[] { "secret", "token", "apikey", "api_key", "password", "keystore" })
        {
            Assert.DoesNotContain(forbidden, text, StringComparison.OrdinalIgnoreCase);
        }
    }

    [Fact]
    public async Task Remove_forgets_a_project_without_deleting_its_files()
    {
        var catalog = await ProjectCatalog.LoadAsync(CatalogDir);
        var project = await catalog.CreateAsync("Keep", ProjectsDir);

        await catalog.RemoveAsync(project.Id);

        Assert.Empty(catalog.Recent);
        Assert.True(Directory.Exists(project.RootPath));
    }

    [Fact]
    public async Task Load_reports_a_corrupt_catalog_as_invalid_data()
    {
        Directory.CreateDirectory(CatalogDir);
        await File.WriteAllTextAsync(
            Path.Combine(CatalogDir, ProjectCatalog.CatalogFileName),
            "{ not a catalog");

        await Assert.ThrowsAsync<InvalidDataException>(() => ProjectCatalog.LoadAsync(CatalogDir));
    }

    [Fact]
    public async Task Open_reports_corrupt_project_metadata_as_invalid_data()
    {
        var catalog = await ProjectCatalog.LoadAsync(CatalogDir);
        var root = Path.Combine(ProjectsDir, "Corrupt");
        Directory.CreateDirectory(root);
        await File.WriteAllTextAsync(
            Path.Combine(root, ProjectCatalog.MetadataFileName),
            "{ not metadata");

        await Assert.ThrowsAsync<InvalidDataException>(() => catalog.OpenAsync(root));
    }

    [Fact]
    public async Task Create_refuses_to_overwrite_an_existing_project()
    {
        var catalog = await ProjectCatalog.LoadAsync(CatalogDir);
        var original = await catalog.CreateAsync("Same", ProjectsDir);

        await Assert.ThrowsAsync<ArgumentException>(
            () => catalog.CreateAsync("Same", ProjectsDir));

        var metadata = await File.ReadAllTextAsync(
            Path.Combine(original.RootPath, ProjectCatalog.MetadataFileName));
        Assert.Contains(original.Id, metadata, StringComparison.Ordinal);
        Assert.Single(catalog.Recent);
    }
}
