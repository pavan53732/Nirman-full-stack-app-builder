using System.Text.Json;

namespace Nirman.App.Presentation;

/// <summary>
/// The build identity a preview is bound to (build spec §69.4, technical
/// architecture §73.5.1), as the projection reads it. Every member is nullable
/// because a durable event carries only what it was given. Every member is nullable because the durable preview
/// event carries what it was given: a field the supervisor did not report stays
/// absent here rather than being filled with a guess.
/// </summary>
/// <param name="TaskId">The task the preview belongs to.</param>
/// <param name="PreviewRevisionId">The preview revision identity.</param>
/// <param name="ProjectRevisionId">The project revision the candidate was built from.</param>
/// <param name="CheckpointId">The checkpoint the candidate was built from.</param>
/// <param name="SourceFingerprint">The source fingerprint of that revision.</param>
/// <param name="AssetManifestVersion">The asset-manifest version the candidate carries.</param>
/// <param name="TechnologyPlanVersion">The technology-plan version the candidate was resolved against.</param>
/// <param name="AndroidProfile">The declared Android profile the candidate is validated against.</param>
/// <param name="ArtifactId">The artifact identity the revision was built into.</param>
/// <param name="ArtifactFingerprint">The artifact fingerprint.</param>
/// <param name="BuildIdentity">The declared build identity token.</param>
public sealed record PreviewProjectionIdentity(
    string? TaskId,
    string? PreviewRevisionId,
    string? ProjectRevisionId,
    string? CheckpointId,
    string? SourceFingerprint,
    string? AssetManifestVersion,
    string? TechnologyPlanVersion,
    string? AndroidProfile,
    string? ArtifactId,
    string? ArtifactFingerprint,
    string? BuildIdentity)
{
    /// <summary>The identity field names, in the order they are listed above.</summary>
    public static IReadOnlyList<string> FieldNames { get; } =
    [
        "taskId",
        "previewRevisionId",
        "projectRevisionId",
        "checkpointId",
        "sourceFingerprint",
        "assetManifestVersion",
        "technologyPlanVersion",
        "androidProfile",
        "artifactId",
        "artifactFingerprint",
        "buildIdentity",
    ];

    /// <summary>The identity fields the supervisor did not report, in reading order.</summary>
    public IReadOnlyList<string> MissingFields
    {
        get
        {
            var values = new Dictionary<string, string?>(StringComparer.Ordinal)
            {
                ["taskId"] = TaskId,
                ["previewRevisionId"] = PreviewRevisionId,
                ["projectRevisionId"] = ProjectRevisionId,
                ["checkpointId"] = CheckpointId,
                ["sourceFingerprint"] = SourceFingerprint,
                ["assetManifestVersion"] = AssetManifestVersion,
                ["technologyPlanVersion"] = TechnologyPlanVersion,
                ["androidProfile"] = AndroidProfile,
                ["artifactId"] = ArtifactId,
                ["artifactFingerprint"] = ArtifactFingerprint,
                ["buildIdentity"] = BuildIdentity,
            };
            return [.. FieldNames.Where(name => string.IsNullOrWhiteSpace(values[name]))];
        }
    }

    /// <summary>Whether every identity field was reported.</summary>
    public bool IsComplete => MissingFields.Count == 0;

    /// <summary>A text label naming the identity, or stating that it is unidentified.</summary>
    public string TextLabel => PreviewRevisionId is { Length: > 0 } revision
        ? $"Preview {revision}"
        : "Unidentified preview";
}

/// <summary>
/// The preview projection of one durable preview event: the authority state the
/// supervisor reported, the build identity the candidate is bound to, and the
/// facts of its launch and transport. It decides nothing and promotes nothing.
/// </summary>
/// <param name="Authority">The projected authority state; never live unless the token says so.</param>
/// <param name="AuthorityToken">The raw <c>previewAuthorityState</c> token, when one was reported.</param>
/// <param name="Build">The build identity the event carried.</param>
/// <param name="Stage">The durable pipeline stage token, when one was reported.</param>
/// <param name="DeviceId">The managed device the preview targets.</param>
/// <param name="EmulatorSessionId">The managed emulator session identity.</param>
/// <param name="InvalidatedReason">Why the revision was invalidated, when it was.</param>
/// <param name="LastKnownGoodPreviewRevisionId">The promoted last-known-good revision, when one exists.</param>
/// <param name="TransportGeneration">The transport generation rolled for the current launch.</param>
/// <param name="Cursor">The durable reconnect cursor the session holds.</param>
/// <param name="RecordedAt">The recording time of the event, in epoch seconds, when reported.</param>
/// <param name="TruthLabel">The §71 truth label, when the event carried one.</param>
/// <param name="Problems">Every field the event did not carry and this build cannot state.</param>
public sealed record PreviewProjectionSnapshot(
    PreviewAuthorityState Authority,
    string? AuthorityToken,
    PreviewProjectionIdentity Build,
    string? Stage,
    string? DeviceId,
    string? EmulatorSessionId,
    string? InvalidatedReason,
    string? LastKnownGoodPreviewRevisionId,
    ulong? TransportGeneration,
    ulong? Cursor,
    ulong? RecordedAt,
    string? TruthLabel,
    IReadOnlyList<string> Problems)
{
    /// <summary>Whether the authority state the supervisor reported is a live one.</summary>
    public bool IsLive => Authority.IsLive;

    /// <summary>Whether the preview is stopped by its authority state.</summary>
    public bool IsStopped => Authority.IsStopped;

    /// <summary>
    /// Reads a preview projection from a durable preview event payload or from a
    /// composed preview document. The session object of the event is read
    /// directly; a flattened document is read from its top level.
    /// </summary>
    /// <param name="payload">The preview payload, when one was projected.</param>
    /// <param name="snapshot">The parsed snapshot, when the payload was an object.</param>
    /// <param name="problems">Every field the payload did not carry.</param>
    /// <returns>True when the payload was an object and produced a snapshot.</returns>
    public static bool TryRead(
        JsonElement? payload,
        out PreviewProjectionSnapshot? snapshot,
        out IReadOnlyList<string> problems)
    {
        snapshot = null;
        var found = new List<string>();
        problems = found;
        if (payload is not { ValueKind: JsonValueKind.Object } element)
        {
            found.Add("The preview projection is absent, so no preview state is known.");
            return false;
        }

        var session = element.TryGetProperty("session", out var sessionElement)
            && sessionElement.ValueKind == JsonValueKind.Object
                ? sessionElement
                : element;
        var request = session.TryGetProperty("request", out var requestElement)
            && requestElement.ValueKind == JsonValueKind.Object
                ? requestElement
                : session;

        var authorityToken = ReadString(session, "authorityState")
            ?? ReadString(session, "previewAuthorityState")
            ?? ReadString(element, "previewAuthorityState")
            ?? ReadString(element, "authorityState");
        if (authorityToken is null)
        {
            found.Add(
                "The preview event carries no 'previewAuthorityState', so the preview surface cannot state where the preview is.");
        }
        else if (!PreviewAuthorityStates.IsKnown(authorityToken))
        {
            found.Add(
                $"The preview event carries the authority state '{authorityToken}', which is not one of the ten schema values.");
        }

        var build = new PreviewProjectionIdentity(
            FirstOf(session, request, "taskId"),
            FirstOf(session, request, "previewRevisionId") ?? ReadString(element, "previewRevisionId"),
            FirstOf(request, session, "projectRevisionId"),
            FirstOf(request, session, "checkpointId"),
            FirstOf(request, session, "sourceFingerprint"),
            FirstOf(request, session, "assetManifestVersion"),
            FirstOf(request, session, "technologyPlanVersion"),
            FirstOf(session, request, "androidProfile"),
            FirstOf(session, request, "artifactId"),
            FirstOf(session, request, "artifactFingerprint"),
            FirstOf(request, session, "buildIdentity"));

        var missingBuild = build.MissingFields;
        if (missingBuild.Count > 0)
        {
            found.Add(
                "The preview event does not carry the build identity field(s) "
                + string.Join(", ", missingBuild.Select(name => $"'{name}'"))
                + "; the preview is not identified by them.");
        }

        var truthLabel = ReadString(session, "truthLabel")
            ?? ReadString(session, "label")
            ?? ReadString(element, "truthLabel")
            ?? ReadString(element, "label");
        if (truthLabel is null)
        {
            found.Add(
                "The preview event carries no §71 truth label, so the surface states the authority state and never a truth claim.");
        }

        snapshot = new PreviewProjectionSnapshot(
            PreviewAuthorityProjection.Project(authorityToken),
            authorityToken,
            build,
            ReadString(session, "stage") ?? ReadString(element, "stage"),
            ReadString(session, "deviceId"),
            ReadString(session, "emulatorSessionId"),
            ReadString(session, "invalidatedReason") ?? ReadString(element, "invalidatedReason"),
            ReadString(session, "lastKnownGoodPreviewRevisionId"),
            ReadUnsigned(session, "transportGeneration"),
            ReadUnsigned(session, "cursor"),
            ReadUnsigned(element, "recordedAt") ?? ReadUnsigned(session, "updatedAt"),
            truthLabel,
            found);
        return true;
    }

    private static string? FirstOf(JsonElement primary, JsonElement fallback, string name) =>
        ReadString(primary, name) ?? ReadString(fallback, name);

    private static string? ReadString(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static ulong? ReadUnsigned(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object
        && element.TryGetProperty(name, out var value)
        && value.TryGetUInt64(out var parsed)
            ? parsed
            : null;
}
