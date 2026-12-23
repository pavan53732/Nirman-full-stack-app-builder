namespace Nirman.App.Helpers;

/// <summary>
/// One icon for a workspace path: the Segoe Fluent glyph, the theme brush key
/// that tints it, and what the file is.
/// </summary>
/// <param name="Glyph">The Segoe Fluent Icons glyph.</param>
/// <param name="BrushKey">The theme brush resource key the glyph is drawn with.</param>
/// <param name="TypeLabel">The file type in sentence case, for tooltips and automation names.</param>
/// <param name="RequiresCredentialMasking">
/// True for files that hold credentials. The editor must show its masked banner
/// before such a file's content is displayed.
/// </param>
public sealed record FileTypeIcon(string Glyph, string BrushKey, string TypeLabel, bool RequiresCredentialMasking);

/// <summary>
/// Maps a workspace path to its icon. The mapping is a pure function of the
/// path: the same file always gets the same glyph and tint, and the tint is a
/// theme token rather than a literal color so it follows the active theme. Files
/// that conventionally hold credentials are flagged so their content is never
/// shown unmasked.
/// </summary>
public static class FileIconHelper
{
    /// <summary>The folder glyph.</summary>
    public const string FolderGlyph = "\uE8B7";

    /// <summary>The code file glyph.</summary>
    public const string CodeGlyph = "\uE943";

    /// <summary>The configuration file glyph.</summary>
    public const string ConfigGlyph = "\uE713";

    /// <summary>The package artifact glyph.</summary>
    public const string ArtifactGlyph = "\uE7B8";

    /// <summary>The credential and policy glyph.</summary>
    public const string CredentialGlyph = "\uEA18";

    private static readonly FileTypeIcon Fallback =
        new(CodeGlyph, "NirmanTextMutedBrush", "File", RequiresCredentialMasking: false);

    private static readonly FileTypeIcon Directory =
        new(FolderGlyph, "NirmanTextMutedBrush", "Folder", RequiresCredentialMasking: false);

    private static readonly Dictionary<string, FileTypeIcon> ByExtension = new(StringComparer.OrdinalIgnoreCase)
    {
        [".kt"] = new(CodeGlyph, "NirmanSyntaxKeywordBrush", "Kotlin source", RequiresCredentialMasking: false),
        [".kts"] = new(CodeGlyph, "NirmanSyntaxKeywordBrush", "Kotlin build script", RequiresCredentialMasking: false),
        [".java"] = new(CodeGlyph, "NirmanWarningFgBrush", "Java source", RequiresCredentialMasking: false),
        [".xml"] = new(CodeGlyph, "NirmanInfoFgBrush", "XML resource", RequiresCredentialMasking: false),
        [".gradle"] = new(ConfigGlyph, "NirmanSyntaxTypeBrush", "Gradle build file", RequiresCredentialMasking: false),
        [".toml"] = new(ConfigGlyph, "NirmanSyntaxTypeBrush", "Version catalog", RequiresCredentialMasking: false),
        [".json"] = new(ConfigGlyph, "NirmanSyntaxTypeBrush", "JSON file", RequiresCredentialMasking: false),
        [".properties"] = new(ConfigGlyph, "NirmanSyntaxTypeBrush", "Properties file", RequiresCredentialMasking: false),
        [".cpp"] = new(CodeGlyph, "NirmanProjectedFgBrush", "C++ source", RequiresCredentialMasking: false),
        [".cc"] = new(CodeGlyph, "NirmanProjectedFgBrush", "C++ source", RequiresCredentialMasking: false),
        [".c"] = new(CodeGlyph, "NirmanProjectedFgBrush", "C source", RequiresCredentialMasking: false),
        [".h"] = new(CodeGlyph, "NirmanProjectedFgBrush", "C header", RequiresCredentialMasking: false),
        [".hpp"] = new(CodeGlyph, "NirmanProjectedFgBrush", "C++ header", RequiresCredentialMasking: false),
        [".apk"] = new(ArtifactGlyph, "NirmanSuccessFgBrush", "Android package", RequiresCredentialMasking: false),
        [".aab"] = new(ArtifactGlyph, "NirmanSuccessFgBrush", "Android app bundle", RequiresCredentialMasking: false),
        [".env"] = new(CredentialGlyph, "NirmanErrorFgBrush", "Environment secrets", RequiresCredentialMasking: true),
        [".keystore"] = new(CredentialGlyph, "NirmanErrorFgBrush", "Signing keystore", RequiresCredentialMasking: true),
        [".jks"] = new(CredentialGlyph, "NirmanErrorFgBrush", "Signing keystore", RequiresCredentialMasking: true),
        [".pem"] = new(CredentialGlyph, "NirmanErrorFgBrush", "Certificate or key", RequiresCredentialMasking: true),
        [".key"] = new(CredentialGlyph, "NirmanErrorFgBrush", "Private key", RequiresCredentialMasking: true),
    };

    private static readonly Dictionary<string, FileTypeIcon> ByFileName = new(StringComparer.OrdinalIgnoreCase)
    {
        ["AndroidManifest.xml"] = new(CodeGlyph, "NirmanInfoFgBrush", "Android manifest", RequiresCredentialMasking: false),
        ["CMakeLists.txt"] = new(CodeGlyph, "NirmanProjectedFgBrush", "CMake build file", RequiresCredentialMasking: false),
        ["gradle.properties"] = new(ConfigGlyph, "NirmanSyntaxTypeBrush", "Gradle properties", RequiresCredentialMasking: false),
        ["local.properties"] = new(ConfigGlyph, "NirmanSyntaxTypeBrush", "Local toolchain paths", RequiresCredentialMasking: false),
        ["libs.versions.toml"] = new(ConfigGlyph, "NirmanSyntaxTypeBrush", "Version catalog", RequiresCredentialMasking: false),
        [".env"] = new(CredentialGlyph, "NirmanErrorFgBrush", "Environment secrets", RequiresCredentialMasking: true),
        [".env.local"] = new(CredentialGlyph, "NirmanErrorFgBrush", "Environment secrets", RequiresCredentialMasking: true),
    };

    private static readonly (string Prefix, FileTypeIcon Icon)[] CredentialDottedNames =
    [
        (".env", new(CredentialGlyph, "NirmanErrorFgBrush", "Environment secrets", RequiresCredentialMasking: true)),
        (".keystore", new(CredentialGlyph, "NirmanErrorFgBrush", "Signing keystore", RequiresCredentialMasking: true)),
        (".pem", new(CredentialGlyph, "NirmanErrorFgBrush", "Certificate or key", RequiresCredentialMasking: true)),
        (".key", new(CredentialGlyph, "NirmanErrorFgBrush", "Private key", RequiresCredentialMasking: true)),
    ];

    /// <summary>
    /// The icon for a path. A trailing separator or an empty extension marks a
    /// directory; an unknown file gets the neutral code glyph.
    /// </summary>
    /// <param name="path">A workspace-relative or absolute path.</param>
    /// <param name="isDirectory">Whether the path is known to be a directory.</param>
    /// <returns>The icon, tint key, type label, and credential flag.</returns>
    public static FileTypeIcon ForPath(string? path, bool isDirectory = false)
    {
        if (isDirectory)
        {
            return Directory;
        }

        if (string.IsNullOrWhiteSpace(path))
        {
            return Fallback;
        }

        var trimmed = path.TrimEnd('/', '\\');
        if (trimmed.Length == 0)
        {
            return Directory;
        }

        var name = trimmed[(trimmed.LastIndexOfAny(['/', '\\']) + 1)..];
        if (name.Length == 0)
        {
            return Directory;
        }

        if (ByFileName.TryGetValue(name, out var byName))
        {
            return byName;
        }

        // A dotted name such as ".env.production" is a credential file, whose
        // extension is the environment label rather than the meaningful suffix.
        foreach (var (prefix, icon) in CredentialDottedNames)
        {
            if (name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                return icon;
            }
        }

        var extension = System.IO.Path.GetExtension(name);
        return extension.Length > 0 && ByExtension.TryGetValue(extension, out var byExtension)
            ? byExtension
            : Fallback;
    }

    /// <summary>The glyph alone, for callers that already know their tint.</summary>
    /// <param name="path">A workspace-relative or absolute path.</param>
    /// <param name="isDirectory">Whether the path is a directory.</param>
    /// <returns>The Segoe Fluent glyph.</returns>
    public static string GlyphFor(string? path, bool isDirectory = false) => ForPath(path, isDirectory).Glyph;

    /// <summary>The theme brush key alone, resolvable with a <c>ThemeResource</c> lookup.</summary>
    /// <param name="path">A workspace-relative or absolute path.</param>
    /// <param name="isDirectory">Whether the path is a directory.</param>
    /// <returns>The theme brush resource key.</returns>
    public static string BrushKeyFor(string? path, bool isDirectory = false) => ForPath(path, isDirectory).BrushKey;

    /// <summary>Whether a path conventionally holds credentials and must be masked.</summary>
    /// <param name="path">A workspace-relative or absolute path.</param>
    /// <returns>True when the file holds credential-shaped material.</returns>
    public static bool RequiresCredentialMasking(string? path) => ForPath(path).RequiresCredentialMasking;
}
