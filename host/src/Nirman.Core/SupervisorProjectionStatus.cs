using Nirman.Ipc;

namespace Nirman.Core;

/// <summary>
/// How much authority a supervisor response carries for the presentation
/// projection (build spec §76.3, TA §81.4).
/// <para>
/// Only <see cref="Authoritative"/> state may enter
/// <c>AuthoritativeProjectionState</c>. A provisional response is an admission,
/// not a result, and an untrusted response — a stale rejection, a replayed
/// duplicate, or any terminal failure — must never advance the projection.
/// </para>
/// </summary>
public enum SupervisorProjectionTrust
{
    /// <summary>The command completed and its result is the current projection.</summary>
    Authoritative,

    /// <summary>The command was admitted and is still executing; no durable result exists yet.</summary>
    Provisional,

    /// <summary>The response cannot advance the projection and must not be treated as truth.</summary>
    Untrusted,
}

/// <summary>
/// The <c>status</c> of one <c>UIResponseEnvelope</c> (nirman-schemas.md §1.41),
/// classified for projection use.
/// <para>
/// The status set is closed: <c>COMPLETED</c> is authoritative; <c>ACCEPTED</c>
/// is provisional; <c>STALE</c>, <c>DUPLICATE</c>, <c>REJECTED</c>,
/// <c>CANCELLED</c>, and <c>FAILED</c> are untrusted. A stale command is
/// rejected with the current projection reference (TA §81.3), so its payload
/// describes a projection this client did not produce and must not be applied.
/// </para>
/// </summary>
public sealed record SupervisorProjectionStatus
{
    /// <summary>The status the supervisor reported.</summary>
    public required UiResponseStatus ResponseStatus { get; init; }

    /// <summary>How much authority the response carries.</summary>
    public required SupervisorProjectionTrust Trust { get; init; }

    /// <summary>Whether the response may advance the authoritative projection.</summary>
    public bool IsAuthoritative => Trust == SupervisorProjectionTrust.Authoritative;

    /// <summary>
    /// Whether the response is untrusted: it was rejected as stale, replayed as
    /// a duplicate, or ended in a terminal failure. A projection carrying this
    /// status is evidence of a response, never truth.
    /// </summary>
    public bool IsStale => Trust == SupervisorProjectionTrust.Untrusted;

    /// <summary>A safe, presentation-ready sentence describing the status.</summary>
    public string SafeMessage =>
        ResponseStatus switch
        {
            UiResponseStatus.Completed =>
                "The supervisor completed the command and returned the current projection.",
            UiResponseStatus.Accepted =>
                "The supervisor admitted the command and is still executing it; no result is final yet.",
            UiResponseStatus.Stale =>
                "The supervisor rejected the command as stale. Discard this projection and resubscribe "
                + "from the durable cursor.",
            UiResponseStatus.Duplicate =>
                "The supervisor replayed the result of an already answered request. It is not a new projection.",
            UiResponseStatus.Rejected =>
                "The supervisor rejected the command; the projection did not advance.",
            UiResponseStatus.Cancelled =>
                "The command was cancelled; the projection did not advance.",
            UiResponseStatus.Failed =>
                "The command failed; the projection did not advance.",
            _ =>
                "The supervisor returned an unrecognized status; the projection cannot be trusted.",
        };

    /// <summary>Classifies one response status.</summary>
    /// <param name="status">The status the response envelope carried.</param>
    /// <returns>The classified status.</returns>
    public static SupervisorProjectionStatus Classify(UiResponseStatus status) =>
        status switch
        {
            UiResponseStatus.Completed => new SupervisorProjectionStatus
            {
                ResponseStatus = status,
                Trust = SupervisorProjectionTrust.Authoritative,
            },
            UiResponseStatus.Accepted => new SupervisorProjectionStatus
            {
                ResponseStatus = status,
                Trust = SupervisorProjectionTrust.Provisional,
            },
            _ => new SupervisorProjectionStatus
            {
                ResponseStatus = status,
                Trust = SupervisorProjectionTrust.Untrusted,
            },
        };

    /// <summary>The status of a completed, authoritative response.</summary>
    public static SupervisorProjectionStatus Authoritative { get; } =
        Classify(UiResponseStatus.Completed);
}

/// <summary>
/// A projection could not be read because the response was not authoritative
/// and carried no usable result. It is distinct from
/// <see cref="InvalidDataException"/> on purpose: a malformed response is a
/// defect, while this response is well-formed and says the client must not
/// apply it. It carries the observed status so the caller can choose its typed
/// recovery (build spec §76.3, TA §81.3).
/// </summary>
public sealed class SupervisorProjectionUntrustedException : Exception
{
    /// <summary>Creates the exception for one classified status.</summary>
    /// <param name="status">The status of the response that was read.</param>
    public SupervisorProjectionUntrustedException(SupervisorProjectionStatus status)
        : base(Describe(status))
    {
        Status = status;
    }

    /// <summary>Creates the exception for one classified status and its cause.</summary>
    /// <param name="status">The status of the response that was read.</param>
    /// <param name="innerException">The underlying read failure.</param>
    public SupervisorProjectionUntrustedException(
        SupervisorProjectionStatus status,
        Exception innerException)
        : base(Describe(status), innerException)
    {
        Status = status;
    }

    /// <summary>The status of the response that could not be projected.</summary>
    public SupervisorProjectionStatus Status { get; }

    private static string Describe(SupervisorProjectionStatus? status) =>
        status is null
            ? "The supervisor response could not be projected as an authoritative projection."
            : status.SafeMessage;
}
