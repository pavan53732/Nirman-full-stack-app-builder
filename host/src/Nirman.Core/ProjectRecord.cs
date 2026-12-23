namespace Nirman.Core;

/// <summary>
/// One Nirman project as the shell knows it. The record holds no secret and no
/// credential: provider keys live in the OS keychain, never here.
/// </summary>
/// <param name="Id">Stable project identity.</param>
/// <param name="Name">Display name.</param>
/// <param name="RootPath">Absolute project directory.</param>
/// <param name="CreatedAt">When the project was created.</param>
/// <param name="LastOpenedAt">When the shell last opened it.</param>
public sealed record ProjectRecord(
    string Id,
    string Name,
    string RootPath,
    DateTimeOffset CreatedAt,
    DateTimeOffset LastOpenedAt);
