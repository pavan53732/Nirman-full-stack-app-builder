using System.Text;
using Nirman.App.Presentation;

namespace Nirman.App.Services;

/// <summary>
/// Persists the frontend's own view preferences under the user's local
/// application data directory (TA §57.6). This is client-local presentation
/// state: it holds no task, policy, credential, or completion truth, and the
/// supervisor never reads it.
/// </summary>
/// <remarks>
/// Saves are serialized per store and each write swaps a uniquely named
/// temporary file into place, so two concurrent handlers (the settings page
/// writes from an <c>async void</c> event handler) can neither collide on a
/// shared temporary name nor leave a half-written preference file.
/// </remarks>
public sealed class UiPreferencesStore : IDisposable
{
    private readonly string _path;
    private readonly SemaphoreSlim _writeLock = new(1, 1);

    /// <summary>Creates a store over the default preference file.</summary>
    public UiPreferencesStore()
        : this(DefaultPath)
    {
    }

    /// <summary>Creates a store over a specific file.</summary>
    /// <param name="path">The preference file path.</param>
    public UiPreferencesStore(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        _path = path;
    }

    /// <summary>The default preference file: <c>%LOCALAPPDATA%\Nirman\ui-preferences.json</c>.</summary>
    public static string DefaultPath => System.IO.Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "Nirman",
        "ui-preferences.json");

    /// <summary>The file the store reads and writes.</summary>
    public string FilePath => _path;

    /// <summary>
    /// Loads the stored preferences. A missing, unreadable, or invalid file
    /// yields the defaults rather than an error: a preference is never worth
    /// blocking the UI.
    /// </summary>
    /// <returns>The preferences to use.</returns>
    public UiPreferences Load()
    {
        try
        {
            return File.Exists(_path)
                ? UiPreferences.Parse(File.ReadAllText(_path, Encoding.UTF8))
                : UiPreferences.Default;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return UiPreferences.Default;
        }
    }

    /// <summary>
    /// Saves the preferences through a uniquely named sibling temporary file
    /// and an atomic replacing move, so an interrupted write leaves the previous
    /// file intact and concurrent saves cannot interleave.
    /// </summary>
    /// <param name="preferences">The preferences to store.</param>
    /// <param name="cancellationToken">Cancels the write.</param>
    /// <returns>A task that completes when the file is replaced.</returns>
    public async Task SaveAsync(UiPreferences preferences, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(preferences);
        var content = preferences.Serialize();
        await _writeLock.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            await AtomicTextFile.WriteAsync(_path, content, cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    /// <summary>
    /// Saves the preferences synchronously under the same serialization rule as
    /// <see cref="SaveAsync"/>. A caller that cannot await (a shutdown path)
    /// still cannot interleave with an asynchronous save.
    /// </summary>
    /// <param name="preferences">The preferences to store.</param>
    public void Save(UiPreferences preferences)
    {
        ArgumentNullException.ThrowIfNull(preferences);
        var content = preferences.Serialize();
        _writeLock.Wait();
        try
        {
            AtomicTextFile.Write(_path, content);
        }
        finally
        {
            _writeLock.Release();
        }
    }

    /// <summary>Releases the write lock.</summary>
    public void Dispose() => _writeLock.Dispose();
}
