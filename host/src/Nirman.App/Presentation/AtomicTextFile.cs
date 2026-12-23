using System.Text;

namespace Nirman.App.Presentation;

/// <summary>
/// Writes a small text file atomically: the content goes to a temporary file
/// named uniquely for this write, is flushed to the device, and is then swapped
/// into place with a replacing move. A concurrent writer therefore cannot
/// collide on a fixed temporary name, and a reader never observes a partially
/// written file.
/// <para>
/// This is presentation-local state only (preferences and event cursors). It is
/// never used for task, policy, credential, or completion truth, which the
/// supervisor owns.
/// </para>
/// </summary>
public static class AtomicTextFile
{
    private static readonly UTF8Encoding Utf8NoBom = new(encoderShouldEmitUTF8Identifier: false);

    /// <summary>Writes the text, replacing any existing file atomically.</summary>
    /// <param name="path">The destination file.</param>
    /// <param name="content">The complete content.</param>
    /// <param name="cancellationToken">Cancels the write.</param>
    /// <returns>A task that completes when the file has been replaced.</returns>
    public static async Task WriteAsync(string path, string content, CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        ArgumentNullException.ThrowIfNull(content);
        var temporary = Prepare(path);
        try
        {
            var bytes = Utf8NoBom.GetBytes(content);
            var options = new FileStreamOptions
            {
                Mode = FileMode.CreateNew,
                Access = FileAccess.Write,
                Share = FileShare.None,
                Options = FileOptions.Asynchronous | FileOptions.WriteThrough,
            };
            var stream = new FileStream(temporary, options);
            await using (stream.ConfigureAwait(false))
            {
                await stream.WriteAsync(bytes, cancellationToken).ConfigureAwait(false);
                await stream.FlushAsync(cancellationToken).ConfigureAwait(false);
                stream.Flush(flushToDisk: true);
            }

            Replace(temporary, path);
        }
        catch
        {
            Discard(temporary);
            throw;
        }
    }

    /// <summary>Writes the text synchronously, replacing any existing file atomically.</summary>
    /// <param name="path">The destination file.</param>
    /// <param name="content">The complete content.</param>
    public static void Write(string path, string content)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        ArgumentNullException.ThrowIfNull(content);
        var temporary = Prepare(path);
        try
        {
            using (var stream = new FileStream(
                temporary,
                new FileStreamOptions
                {
                    Mode = FileMode.CreateNew,
                    Access = FileAccess.Write,
                    Share = FileShare.None,
                    Options = FileOptions.WriteThrough,
                }))
            {
                var bytes = Utf8NoBom.GetBytes(content);
                stream.Write(bytes, 0, bytes.Length);
                stream.Flush(flushToDisk: true);
            }

            Replace(temporary, path);
        }
        catch
        {
            Discard(temporary);
            throw;
        }
    }

    private static string Prepare(string path)
    {
        var directory = Path.GetDirectoryName(path);
        if (!string.IsNullOrEmpty(directory))
        {
            Directory.CreateDirectory(directory);
        }

        return $"{path}.{Guid.NewGuid():N}.tmp";
    }

    private static void Replace(string temporary, string path)
    {
        if (File.Exists(path))
        {
            // Replace is the atomic same-volume swap on NTFS. A file system that
            // cannot replace still gets the whole file via the overwriting move.
            try
            {
                File.Replace(temporary, path, destinationBackupFileName: null);
                return;
            }
            catch (IOException)
            {
                File.Move(temporary, path, overwrite: true);
                return;
            }
            catch (PlatformNotSupportedException)
            {
                File.Move(temporary, path, overwrite: true);
                return;
            }
        }

        File.Move(temporary, path);
    }

    private static void Discard(string temporary)
    {
        try
        {
            File.Delete(temporary);
        }
        catch (IOException)
        {
            // A leftover temporary file is harmless; the next write uses a
            // different unique name and never reads it.
        }
        catch (UnauthorizedAccessException)
        {
        }
    }
}
