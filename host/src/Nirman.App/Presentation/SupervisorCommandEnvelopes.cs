using System.Text.Json;
using Nirman.Ipc;

namespace Nirman.App.Presentation;

/// <summary>
/// One prepared command envelope together with the registry contract it was
/// built from (build spec §76.1). The draft is what a surface inspects before it
/// sends: the canonical spec, the availability the supervisor reports, and the
/// payload fields whose values follow the §76.2 sensitive-field policy.
/// </summary>
/// <param name="Spec">The canonical registry entry the envelope was built from.</param>
/// <param name="Envelope">The transport envelope.</param>
/// <param name="Availability">Whether this build's supervisor serves the command.</param>
/// <param name="RequiresIdempotencyKey">Whether the registry requires a retry key.</param>
/// <param name="SensitiveFields">The payload fields whose values are never displayed or logged.</param>
public sealed record CommandEnvelopeDraft(
    CommandSpec Spec,
    UiCommandEnvelope Envelope,
    CommandAvailability Availability,
    bool RequiresIdempotencyKey,
    IReadOnlyList<string> SensitiveFields)
{
    /// <summary>The canonical command kind.</summary>
    public string CommandKind => Envelope.CommandKind;

    /// <summary>Whether the command may be sent at all.</summary>
    public bool IsServable => Availability.IsServable;

    /// <summary>
    /// Whether a payload field's value follows the sensitive-field policy and
    /// must be masked before display or logging.
    /// </summary>
    /// <param name="fieldName">The payload field name.</param>
    /// <returns>True when the field is declared sensitive for this command.</returns>
    public bool IsSensitivePayloadField(string? fieldName) =>
        fieldName is not null && SensitiveFields.Contains(fieldName, StringComparer.Ordinal);
}

/// <summary>
/// Builds authenticated command envelopes from the canonical registry rather
/// than from string literals (build spec §76.1, TA §81.2). Every envelope
/// carries the schema version, the three identity fields, the project scope,
/// the expected projection revision, correlation, causation, an idempotency key
/// when the registry requires one, and the sensitive-field policy.
/// <para>
/// This type decides nothing: it refuses an unregistered kind and a missing
/// required idempotency key, and it never invents a success. Whether the
/// supervisor serves the kind is reported through
/// <see cref="CommandAvailabilityCatalog"/> so the caller can disable the
/// control instead of sending a command that is certain to be refused.
/// </para>
/// </summary>
public static class SupervisorCommandEnvelopes
{
    /// <summary>
    /// The sensitive-field policy name every envelope carries. The canonical
    /// schema defines the policy as a name, and this build's supervisor speaks
    /// this one value; the per-command field list travels beside the envelope in
    /// <see cref="CommandEnvelopeDraft.SensitiveFields"/> so the client masks
    /// exactly the fields the registry declares.
    /// </summary>
    public const string SensitiveFieldPolicy = "default";

    /// <summary>A fresh correlation identity for one command.</summary>
    /// <returns>A 128-bit identity in hexadecimal form.</returns>
    public static string NewCorrelationId() => Guid.NewGuid().ToString("N");

    /// <summary>
    /// Builds one command envelope from its canonical registry entry.
    /// </summary>
    /// <param name="identity">The authenticated installation, user, and UI identity.</param>
    /// <param name="commandKind">A canonical kind, or one of the four lifecycle UI aliases.</param>
    /// <param name="projectScope">The project the command is bound to.</param>
    /// <param name="payload">The command payload.</param>
    /// <param name="idempotencyKey">The retry key; required by the registry for most commands.</param>
    /// <param name="causationId">The identity of the event or command this one answers.</param>
    /// <param name="correlationId">The correlation identity, minted when omitted.</param>
    /// <param name="expectedProjectionRevision">The projection revision the caller holds.</param>
    /// <returns>The draft envelope and the contract it satisfies.</returns>
    /// <exception cref="ArgumentException">The kind is not registered or a required key is missing.</exception>
    public static CommandEnvelopeDraft Create(
        SupervisorClientIdentity identity,
        string commandKind,
        string projectScope,
        JsonElement payload,
        string? idempotencyKey = null,
        string? causationId = null,
        string? correlationId = null,
        ulong expectedProjectionRevision = 0)
    {
        ArgumentNullException.ThrowIfNull(identity);
        ArgumentException.ThrowIfNullOrWhiteSpace(commandKind);
        ArgumentException.ThrowIfNullOrWhiteSpace(projectScope);

        var spec = CommandRegistry.Resolve(commandKind)
            ?? throw new ArgumentException(
                $"'{commandKind}' is not a registered command kind.", nameof(commandKind));
        var requiresKey = string.Equals(spec.IdempotencyPolicy, "REQUIRES_IDEMPOTENCY_KEY", StringComparison.Ordinal);
        if (requiresKey && string.IsNullOrWhiteSpace(idempotencyKey))
        {
            throw new ArgumentException(
                $"'{spec.Kind}' requires an idempotency key.", nameof(idempotencyKey));
        }

        var envelope = new UiCommandEnvelope
        {
            SchemaVersion = IpcContract.SchemaVersion,
            InstallationId = identity.InstallationId,
            UserScope = identity.UserScope,
            ProjectScope = projectScope,
            CommandKind = spec.Kind,
            Payload = payload,
            ExpectedProjectionRevision = expectedProjectionRevision,
            IdempotencyKey = string.IsNullOrWhiteSpace(idempotencyKey) ? null : idempotencyKey,
            CorrelationId = string.IsNullOrWhiteSpace(correlationId) ? NewCorrelationId() : correlationId,
            CausationId = string.IsNullOrWhiteSpace(causationId) ? null : causationId,
            SensitiveFieldPolicy = SensitiveFieldPolicy,
        };

        // The registry check is the supervisor's own admission rule, so the
        // client proves the envelope it built would pass it instead of assuming.
        if (!envelope.TryCheckSchemaVersion(out _) || !envelope.TryCheckCommandKind(out _, out _))
        {
            throw new InvalidOperationException(
                $"The envelope for '{spec.Kind}' does not satisfy the registry contract.");
        }

        return new CommandEnvelopeDraft(
            spec,
            envelope,
            CommandAvailabilityCatalog.Resolve(spec.Kind)
                ?? throw new InvalidOperationException($"'{spec.Kind}' has no availability entry."),
            requiresKey,
            spec.SensitiveFields);
    }

    /// <summary>
    /// A retry identity for one command execution. A caller that retries after a
    /// transport failure reuses this value so the supervisor can replay the
    /// prior outcome instead of running the command twice.
    /// </summary>
    /// <param name="commandKind">The canonical command kind.</param>
    /// <returns>The idempotency key.</returns>
    public static string NewIdempotencyKey(string commandKind) =>
        $"{commandKind}-{Guid.NewGuid():N}";
}
