namespace Nirman.Ipc;

/// <summary>
/// One of the twenty-one canonical worker roles (ADR-049, amended by ADR-227),
/// mirroring <c>WorkerRole</c> in <c>crates/nirman-ipc/src/lib.rs</c>.
/// <para>
/// The canonical spelling of a role is its registry display name, which
/// <see cref="WorkerRoles.RegistryName"/> returns.
/// <see cref="WorkerRoles.Parse"/> accepts exactly those names and rejects every
/// other string, so a legacy label such as <c>IMPLEMENTATION_WORKER</c> can
/// never silently stand in for a registered role.
/// </para>
/// </summary>
public enum WorkerRole
{
    /// <summary>Goal decomposition, routing, and synthesis.</summary>
    PrimaryOrchestrator,

    /// <summary>Repository-wide read-only search.</summary>
    RepositoryScout,

    /// <summary>Requirement elicitation and planning.</summary>
    RequirementsPlanner,

    /// <summary>Architecture and interface design.</summary>
    ArchitectureWorker,

    /// <summary>User-interface implementation.</summary>
    UiWorker,

    /// <summary>Android data layer and integrations.</summary>
    AndroidDataAndIntegrationWorker,

    /// <summary>Test authoring and quality assurance.</summary>
    TestAndQaWorker,

    /// <summary>Failure diagnosis and repair.</summary>
    DebuggingWorker,

    /// <summary>Security review.</summary>
    SecurityWorker,

    /// <summary>Visual and accessibility review.</summary>
    VisualQaWorker,

    /// <summary>Performance analysis.</summary>
    PerformanceWorker,

    /// <summary>Documentation authoring.</summary>
    DocumentationWorker,

    /// <summary>Release preparation.</summary>
    ReleaseWorker,

    /// <summary>Reconciliation of concurrent work.</summary>
    ReconciliationWorker,

    /// <summary>Emulator install, launch, and scenario driving.</summary>
    EmulatorDriverWorker,

    /// <summary>Read-only root-cause localization.</summary>
    DiagnosticWorker,

    /// <summary>Product copy, localization, and accessibility text.</summary>
    ContentWorker,

    /// <summary>Contract-double authoring and conformance.</summary>
    IntegrationDoubleWorker,

    /// <summary>Read-only adversarial review.</summary>
    CriticWorker,

    /// <summary>Android platform APIs, tooling, and diagnostics.</summary>
    AndroidPlatformWorker,

    /// <summary>The supporting backend/service layer.</summary>
    BackendAndServiceEngineeringWorker,
}

/// <summary>
/// The canonical worker-role registry of <see cref="WorkerRole"/>, mirroring
/// <c>WorkerRole::ALL</c>, <c>as_str</c>, and <c>parse</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
public static class WorkerRoles
{
    /// <summary>Every canonical role, in registry order.</summary>
    public static IReadOnlyList<WorkerRole> All { get; } =
    [
        WorkerRole.PrimaryOrchestrator,
        WorkerRole.RepositoryScout,
        WorkerRole.RequirementsPlanner,
        WorkerRole.ArchitectureWorker,
        WorkerRole.UiWorker,
        WorkerRole.AndroidDataAndIntegrationWorker,
        WorkerRole.TestAndQaWorker,
        WorkerRole.DebuggingWorker,
        WorkerRole.SecurityWorker,
        WorkerRole.VisualQaWorker,
        WorkerRole.PerformanceWorker,
        WorkerRole.DocumentationWorker,
        WorkerRole.ReleaseWorker,
        WorkerRole.ReconciliationWorker,
        WorkerRole.EmulatorDriverWorker,
        WorkerRole.DiagnosticWorker,
        WorkerRole.ContentWorker,
        WorkerRole.IntegrationDoubleWorker,
        WorkerRole.CriticWorker,
        WorkerRole.AndroidPlatformWorker,
        WorkerRole.BackendAndServiceEngineeringWorker,
    ];

    /// <summary>The canonical registry name of a role.</summary>
    /// <param name="role">The role.</param>
    /// <returns>The display name the registry uses.</returns>
    public static string RegistryName(this WorkerRole role) => role switch
    {
        WorkerRole.PrimaryOrchestrator => "Primary Orchestrator",
        WorkerRole.RepositoryScout => "Repository Scout",
        WorkerRole.RequirementsPlanner => "Requirements Planner",
        WorkerRole.ArchitectureWorker => "Architecture Worker",
        WorkerRole.UiWorker => "UI Worker",
        WorkerRole.AndroidDataAndIntegrationWorker => "Android Data and Integration Worker",
        WorkerRole.TestAndQaWorker => "Test and QA Worker",
        WorkerRole.DebuggingWorker => "Debugging Worker",
        WorkerRole.SecurityWorker => "Security Worker",
        WorkerRole.VisualQaWorker => "Visual QA Worker",
        WorkerRole.PerformanceWorker => "Performance Worker",
        WorkerRole.DocumentationWorker => "Documentation Worker",
        WorkerRole.ReleaseWorker => "Release Worker",
        WorkerRole.ReconciliationWorker => "Reconciliation Worker",
        WorkerRole.EmulatorDriverWorker => "Emulator Driver Worker",
        WorkerRole.DiagnosticWorker => "Diagnostic Worker",
        WorkerRole.ContentWorker => "Content Worker",
        WorkerRole.IntegrationDoubleWorker => "Integration Double Worker",
        WorkerRole.CriticWorker => "Critic Worker",
        WorkerRole.AndroidPlatformWorker => "Android Platform Worker",
        WorkerRole.BackendAndServiceEngineeringWorker => "Backend & Service Engineering Worker",
        _ => throw new ArgumentOutOfRangeException(nameof(role), role, "Unregistered worker role."),
    };

    /// <summary>Resolves a canonical role name; unknown names are rejected.</summary>
    /// <param name="value">A registry display name, surrounding whitespace allowed.</param>
    /// <returns>The role, or <see langword="null"/> when the name is not canonical.</returns>
    public static WorkerRole? Parse(string value)
    {
        ArgumentNullException.ThrowIfNull(value);
        var trimmed = value.Trim();
        foreach (var role in All)
        {
            if (string.Equals(role.RegistryName(), trimmed, StringComparison.Ordinal))
            {
                return role;
            }
        }

        return null;
    }
}
