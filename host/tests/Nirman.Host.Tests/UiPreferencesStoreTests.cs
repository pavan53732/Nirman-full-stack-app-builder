using Nirman.App.Presentation;
using Nirman.App.Services;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The client-local preference store: concurrent saves serialize and each swap
/// is atomic, so an async-void handler and a shutdown save can neither collide
/// on a temporary name nor leave a partially written file.
/// </summary>
public sealed class UiPreferencesStoreTests : IDisposable
{
    private readonly string _directory = Path.Combine(
        Path.GetTempPath(),
        "nirman-preference-tests",
        Guid.NewGuid().ToString("N"));

    private string FilePath => Path.Combine(_directory, "ui-preferences.json");

    [Fact]
    public void A_missing_file_loads_the_defaults()
    {
        using var store = new UiPreferencesStore(FilePath);

        var preferences = store.Load();

        Assert.Equal(UiPreferences.Default, preferences);
    }

    [Fact]
    public async Task A_saved_preference_is_read_back()
    {
        using var store = new UiPreferencesStore(FilePath);

        await store.SaveAsync(new UiPreferences("DARK", "WARNING", ExpandTaskGraphByDefault: false));

        var loaded = store.Load();
        Assert.Equal("DARK", loaded.Theme);
        Assert.Equal("WARNING", loaded.LogLevelFilter);
        Assert.False(loaded.ExpandTaskGraphByDefault);
    }

    [Fact]
    public async Task Concurrent_saves_leave_one_intact_file_and_no_temporary_files()
    {
        using var store = new UiPreferencesStore(FilePath);
        var themes = new[] { "SYSTEM", "LIGHT", "DARK" };
        var saves = Enumerable.Range(0, 40).Select(index => store.SaveAsync(
            new UiPreferences(
                themes[index % themes.Length],
                index % 2 == 0 ? "INFO" : "ERROR",
                ExpandTaskGraphByDefault: index % 3 == 0)));

        await Task.WhenAll(saves);

        var loaded = store.Load();
        Assert.Contains(loaded.Theme, themes);
        Assert.Contains(loaded.LogLevelFilter, new[] { "INFO", "ERROR" });
        Assert.Empty(Directory.GetFiles(_directory, "*.tmp"));
        Assert.Single(Directory.GetFiles(_directory));
    }

    [Fact]
    public async Task A_synchronous_save_interleaves_safely_with_an_asynchronous_one()
    {
        using var store = new UiPreferencesStore(FilePath);
        var tasks = new List<Task>();

        for (var index = 0; index < 20; index++)
        {
            if (index % 2 == 0)
            {
                store.Save(new UiPreferences("LIGHT", "DEBUG", ExpandTaskGraphByDefault: true));
            }
            else
            {
                tasks.Add(store.SaveAsync(new UiPreferences("DARK", "ERROR", ExpandTaskGraphByDefault: false)));
            }
        }

        await Task.WhenAll(tasks);

        Assert.Contains(store.Load().Theme, new[] { "LIGHT", "DARK" });
        Assert.Empty(Directory.GetFiles(_directory, "*.tmp"));
    }

    [Fact]
    public void An_unreadable_file_loads_the_defaults()
    {
        Directory.CreateDirectory(_directory);
        File.WriteAllText(FilePath, "{ not json");
        using var store = new UiPreferencesStore(FilePath);

        Assert.Equal(UiPreferences.Default, store.Load());
    }

    [Fact]
    public void The_persisted_keys_are_unchanged()
    {
        using var store = new UiPreferencesStore(FilePath);
        store.Save(new UiPreferences("DARK", "WARNING", ExpandTaskGraphByDefault: false));

        var body = File.ReadAllText(FilePath);

        Assert.Contains("\"theme\"", body, StringComparison.Ordinal);
        Assert.Contains("\"logLevelFilter\"", body, StringComparison.Ordinal);
        Assert.Contains("\"expandTaskGraphByDefault\"", body, StringComparison.Ordinal);
    }

    /// <inheritdoc />
    public void Dispose()
    {
        try
        {
            if (Directory.Exists(_directory))
            {
                Directory.Delete(_directory, recursive: true);
            }
        }
        catch (IOException)
        {
            // A leftover test directory is harmless.
        }
    }
}
