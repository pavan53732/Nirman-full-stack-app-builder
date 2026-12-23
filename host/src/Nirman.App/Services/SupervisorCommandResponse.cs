using System.Globalization;
using System.Text.Json;
using Nirman.Ipc;

namespace Nirman.App.Services;

/// <summary>
/// The successful supervisor reply to one command (build spec §76.2). The
/// envelope is the live object the supervisor sent: this type adds read-only
/// accessors and decides nothing.
/// </summary>
/// <param name="Envelope">The response envelope.</param>
public sealed record SupervisorCommandResponse(UiResponseEnvelope Envelope)
{
    /// <summary>The outcome status the supervisor reported.</summary>
    public UiResponseStatus Status => Envelope.Status;

    /// <summary>The durable event range the command produced, when it produced one.</summary>
    public EventRange? EventRange => Envelope.EventRangeOptional;

    /// <summary>The projection revision the response was computed against.</summary>
    public ulong ProjectionRevision => RevisionOf(Envelope);

    /// <summary>The inline result object, when the response carried one.</summary>
    public JsonElement? Result
    {
        get
        {
            var result = ResultOf(Envelope);
            return result.ValueKind is JsonValueKind.Undefined or JsonValueKind.Null ? null : result;
        }
    }

    /// <summary>
    /// The inline result of a response. The canonical result reference is
    /// untyped and this build has no out-of-band result store, so the reference
    /// carries the result object itself.
    /// </summary>
    /// <param name="envelope">The response envelope.</param>
    /// <returns>The result element, or <c>default</c> when the response carried none.</returns>
    public static JsonElement ResultOf(UiResponseEnvelope envelope)
    {
        ArgumentNullException.ThrowIfNull(envelope);
        return envelope.ResultRefOptional ?? default;
    }

    /// <summary>
    /// The projection revision a response was computed against: the result's own
    /// revision when it reports one, otherwise the revision encoded in the
    /// projection snapshot reference.
    /// </summary>
    /// <param name="envelope">The response envelope.</param>
    /// <returns>The revision, or zero when the response names none.</returns>
    public static ulong RevisionOf(UiResponseEnvelope envelope)
    {
        ArgumentNullException.ThrowIfNull(envelope);
        var result = ResultOf(envelope);
        if (result.ValueKind == JsonValueKind.Object
            && result.TryGetProperty("projectionRevision", out var revision)
            && revision.TryGetUInt64(out var reported))
        {
            return reported;
        }

        var reference = envelope.ProjectionSnapshotRefOptional;
        if (!string.IsNullOrEmpty(reference))
        {
            var separator = reference.LastIndexOf(':');
            if (separator >= 0
                && ulong.TryParse(
                    reference[(separator + 1)..],
                    NumberStyles.None,
                    CultureInfo.InvariantCulture,
                    out var referenced))
            {
                return referenced;
            }
        }

        return 0;
    }
}
