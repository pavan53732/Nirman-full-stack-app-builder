namespace Nirman.Ipc;

/// <summary>
/// The canonical category of each frontend-boundary error code
/// (nirman-schemas.md §1.42), mirroring <c>UIErrorCode::category</c> in
/// <c>crates/nirman-ipc/src/lib.rs</c>.
/// </summary>
public static class UiErrorCodeExtensions
{
    /// <summary>
    /// The canonical category of this error code. The mapping is the Rust one,
    /// so a code and its category cannot disagree across the two
    /// implementations.
    /// </summary>
    /// <param name="code">The stable error code.</param>
    /// <returns>The canonical error category.</returns>
    /// <exception cref="ArgumentOutOfRangeException">The code is not a registered member.</exception>
    public static UiErrorCategory Category(this UiErrorCode code) => code switch
    {
        UiErrorCode.SchemaMismatch
            or UiErrorCode.UnknownCommand
            or UiErrorCode.InvalidPayload => UiErrorCategory.Validation,
        UiErrorCode.AuthenticationFailed => UiErrorCategory.Authentication,
        UiErrorCode.ProjectScopeRejected => UiErrorCategory.Scope,
        UiErrorCode.PermissionDenied => UiErrorCategory.Authorization,
        UiErrorCode.StaleProjection => UiErrorCategory.StaleProjection,
        UiErrorCode.IdempotencyConflict => UiErrorCategory.Idempotency,
        UiErrorCode.Timeout => UiErrorCategory.Timeout,
        UiErrorCode.Cancelled => UiErrorCategory.Cancellation,
        UiErrorCode.ReplayGap
            or UiErrorCode.InvalidTransition => UiErrorCategory.Conflict,
        UiErrorCode.Unavailable => UiErrorCategory.Unavailable,
        UiErrorCode.Internal => UiErrorCategory.Internal,
        _ => throw new ArgumentOutOfRangeException(nameof(code), code, "Unregistered error code."),
    };
}
