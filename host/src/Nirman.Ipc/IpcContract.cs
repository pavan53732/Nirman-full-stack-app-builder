namespace Nirman.Ipc;

/// <summary>
/// The wire identity shared with the <c>nirman-ipc</c> Rust crate. Every value
/// here mirrors a constant in <c>crates/nirman-ipc/src/lib.rs</c>; a change to
/// one side without the other is a contract defect.
/// </summary>
public static class IpcContract
{
    /// <summary>The IPC schema version carried by every command and response.</summary>
    public const int SchemaVersion = 1;

    /// <summary>
    /// The base supervisor pipe name. TA §57.3: the production name is derived
    /// from the installation identity and the user's session and published in
    /// the supervisor's per-user discovery record; this constant is only the
    /// record's default and the test fixture, never the production name by
    /// itself.
    /// </summary>
    public const string SupervisorPipeName = "nirman-supervisor";

    /// <summary>
    /// The thirty-five canonical command kinds of build spec §76.1, in registry
    /// order, projected from <see cref="CommandRegistry.All"/>. A command
    /// outside this list is rejected by the supervisor before a domain
    /// transaction begins.
    /// </summary>
    public static IReadOnlyList<string> CommandKinds { get; } =
        [.. CommandRegistry.All.Select(static spec => spec.Kind)];
}
