using System.Text;
using Nirman.App.Presentation;

namespace Nirman.App.Services;

/// <summary>
/// The durable event cursor of build spec §76.3, stored as one small JSON file
/// under the user's local application data directory. It exists so a UI restart
/// reconnects from the last acknowledged sequence instead of replaying the whole
/// project from zero, and so a gap is detected instead of hidden.
/// <para>
/// The file is client-local presentation state: the supervisor remains the
/// authority for what events exist and what they mean.
/// </para>
/// </summary>
public sealed class EventCursorFileStore : IEventCursorStore
{
    private readonly string _path;

    /// <summary>Creates a store over one project's cursor file.</summary>
    /// <param name="path">The cursor file path.</param>
    public EventCursorFileStore(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        _path = path;
    }

    /// <summary>The file the cursor is stored in.</summary>
    public string FilePath => _path;

    /// <summary>
    /// The default cursor file for one project:
    /// <c>%LOCALAPPDATA%\Nirman\event-cursor-&lt;project&gt;.json</c>.
    /// </summary>
    /// <param name="projectScope">The project identity.</param>
    /// <returns>The cursor file path.</returns>
    public static string DefaultPathFor(string projectScope)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);
        var safe = new StringBuilder(projectScope.Length);
        foreach (var character in projectScope)
        {
            safe.Append(char.IsLetterOrDigit(character) || character is '-' or '_' ? character : '_');
        }

        return Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "Nirman",
            $"event-cursor-{safe}.json");
    }

    /// <inheritdoc />
    public string? Read()
    {
        try
        {
            return File.Exists(_path) ? File.ReadAllText(_path, Encoding.UTF8) : null;
        }
        catch (IOException)
        {
            return null;
        }
        catch (UnauthorizedAccessException)
        {
            return null;
        }
    }

    /// <inheritdoc />
    public void Write(string content)
    {
        ArgumentNullException.ThrowIfNull(content);
        AtomicTextFile.Write(_path, content);
    }
}
