//! Deterministic command validation: path traversal, shell chaining, and
//! paths outside the approved roots are refused (build spec §23.7, §36).

use crate::path::{
    Containment, PhysicalPath, containment, is_personal_directory, is_protected_path,
    normalize_lexical, resolve_physical,
};
use std::fmt;
use std::path::Path;

/// A reason a command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandViolation {
    /// The command is empty or whitespace.
    Empty,
    /// The command contains a control character.
    ControlCharacter,
    /// The command contains a shell chaining or expansion operator.
    ShellChaining,
    /// The command contains a `..` path component.
    PathTraversal,
    /// The command names a path outside the workspace and every grant.
    PathOutsideApprovedRoots,
    /// The command names a protected credential, secret, or keychain path.
    ProtectedPath,
    /// The command names a user personal directory outside the workspace.
    PersonalDirectory,
    /// The command uses home-directory expansion.
    HomeExpansion,
    /// The command uses a UNC or network-share path.
    UncPath,
    /// The command names a network endpoint (a URL).
    NetworkAccess,
}

impl CommandViolation {
    /// The stable rule identifier recorded in a policy decision.
    #[must_use]
    pub const fn rule_id(self) -> &'static str {
        match self {
            Self::Empty => "command.empty",
            Self::ControlCharacter => "command.control_character",
            Self::ShellChaining => "command.shell_chaining",
            Self::PathTraversal => "command.path_traversal",
            Self::PathOutsideApprovedRoots => "command.path_outside_approved_roots",
            Self::ProtectedPath => "command.protected_path",
            Self::PersonalDirectory => "command.personal_directory",
            Self::HomeExpansion => "command.home_expansion",
            Self::UncPath => "command.unc_path",
            Self::NetworkAccess => "command.network_access",
        }
    }

    /// A human-readable explanation.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Empty => "the command is empty",
            Self::ControlCharacter => "the command contains a control character",
            Self::ShellChaining => "the command contains a shell chaining or expansion operator",
            Self::PathTraversal => "the command contains a parent-directory component",
            Self::PathOutsideApprovedRoots => {
                "the command names a path outside the workspace and every grant"
            }
            Self::ProtectedPath => {
                "the command names a protected credential, secret, or keychain path"
            }
            Self::PersonalDirectory => "the command names a user personal directory",
            Self::HomeExpansion => "the command uses home-directory expansion",
            Self::UncPath => "the command names a UNC or network-share path",
            Self::NetworkAccess => "the command names a network endpoint",
        }
    }
}

impl fmt::Display for CommandViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

/// Validates a command line against the working directory and the host roots
/// the caller admits.
///
/// `cwd` is the directory the command runs in. `host_roots` are the host
/// directories an absolute path in the command may name; a caller under the
/// disposable sandbox profile passes none, so the durable workspace cannot be
/// named there.
///
/// The check is deliberately conservative: anything that could chain a second
/// command, expand a variable, traverse upward, or reach a path outside the
/// approved roots is refused.
pub(crate) fn validate_command(
    command: &str,
    cwd: &Path,
    host_roots: &[&Path],
) -> Result<(), CommandViolation> {
    if command.trim().is_empty() {
        return Err(CommandViolation::Empty);
    }
    if command
        .chars()
        .any(|character| character.is_control() && character != '\t')
    {
        return Err(CommandViolation::ControlCharacter);
    }
    // `; & | < >` chain or redirect; backtick, `$`, `%`, and `^` expand.
    const SHELL_META: &[char] = &[';', '&', '|', '<', '>', '`', '$', '%', '^'];
    if command
        .chars()
        .any(|character| SHELL_META.contains(&character))
    {
        return Err(CommandViolation::ShellChaining);
    }

    let tokens: Vec<&str> = command.split_whitespace().collect();
    let device_side = device_side_tokens(&tokens);
    for (index, raw) in tokens.iter().enumerate() {
        let raw = *raw;
        if device_side.contains(&index) {
            // The device shell or the device filesystem consumes this token;
            // it names no host path, so host-root containment does not apply.
            // The rule checks that are host-independent still do.
            let token = raw.trim_matches(|character| character == '"' || character == '\'');
            if !token.is_empty() {
                validate_common(token)?;
            }
            continue;
        }
        if is_option_like(raw) {
            // `--output=C:\Windows\x` is one whitespace token, but the option
            // name is not a path: only the value is. Checking the whole token
            // as a path would both mis-handle the embedded drive letter and
            // hide the absolute path inside it.
            let option = raw.trim_matches(|character| character == '"' || character == '\'');
            if !option.is_empty() {
                validate_common(option)?;
            }
            if let Some(value) = option_value(raw) {
                validate_token(value, cwd, host_roots)?;
            }
        } else {
            // A token that is not an option is checked whole, and a `=` in it
            // may still introduce a value: both readings are checked, so
            // `C:\Windows\evil=x.txt` is refused as the path it is.
            validate_token(raw, cwd, host_roots)?;
            if let Some(value) = option_value(raw) {
                validate_token(value, cwd, host_roots)?;
            }
        }
    }
    Ok(())
}

/// Whether a token is written as an option rather than as a path or plain
/// argument. A `/`-prefixed token counts only when it carries the `:` of a
/// Windows-style option, so a rooted path such as `/etc/passwd` is still
/// validated as a path.
fn is_option_like(token: &str) -> bool {
    token.starts_with('-') || (token.starts_with('/') && token.contains(':'))
}

/// Indices of tokens that name a path on the Android device rather than on the
/// host, so containment against host roots does not apply to them.
///
/// Only `adb` is interpreted, and only where its grammar is unambiguous: every
/// token after a device-shell subcommand belongs to the device shell, the
/// remote operand of `pull` is its first path operand, and the remote operand
/// of `push` is its last. Every other token stays a host path.
fn device_side_tokens(tokens: &[&str]) -> Vec<usize> {
    let Some(first) = tokens.first() else {
        return Vec::new();
    };
    let tool = first
        .trim_matches(|character| character == '"' || character == '\'')
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default();
    if !tool.eq_ignore_ascii_case("adb") && !tool.eq_ignore_ascii_case("adb.exe") {
        return Vec::new();
    }
    // Skip adb's own options to reach the subcommand. These take a value, so
    // the value (a serial, transport id, host, or port) is not mistaken for
    // the subcommand.
    const VALUE_OPTIONS: &[&str] = &["-s", "-t", "-H", "-P", "-L"];
    let mut index = 1;
    while index < tokens.len() && tokens[index].starts_with('-') {
        index += if VALUE_OPTIONS.contains(&tokens[index]) {
            2
        } else {
            1
        };
    }
    let Some(&subcommand) = tokens.get(index) else {
        return Vec::new();
    };
    let operands: Vec<usize> = (index + 1..tokens.len())
        .filter(|&position| !is_option_like(tokens[position]))
        .collect();
    match subcommand {
        // The device shell interprets everything after the subcommand.
        "shell" | "exec-out" | "exec-in" => (index + 1..tokens.len()).collect(),
        // pull <remote> [<local>...]
        "pull" => operands.into_iter().take(1).collect(),
        // push [<local>...] <remote>
        "push" => operands.into_iter().rev().take(1).collect(),
        _ => Vec::new(),
    }
}

/// Validates one token: a command word or an argument that is not an option
/// value.
fn validate_token(raw: &str, cwd: &Path, host_roots: &[&Path]) -> Result<(), CommandViolation> {
    let token = raw.trim_matches(|character| character == '"' || character == '\'');
    if token.is_empty() {
        return Ok(());
    }
    validate_common(token)?;
    if !is_path_like(token) {
        return Ok(());
    }
    let path = Path::new(token);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    if normalize_lexical(&absolute).is_none() {
        return Err(CommandViolation::PathOutsideApprovedRoots);
    }
    let resolved = match resolve_physical(&absolute) {
        PhysicalPath::Resolved(resolved) => Some(resolved),
        // Nothing exists yet, or the path cannot be inspected; containment
        // below denies an uninspectable path.
        PhysicalPath::NothingExists | PhysicalPath::Unresolvable => None,
    };
    // Protection is checked on the physical target too: a link inside an
    // approved root must not reach a credential directory.
    if resolved.as_deref().is_some_and(is_protected_path) {
        return Err(CommandViolation::ProtectedPath);
    }
    // A relative token is interpreted against the working directory, so it is
    // confined to that directory. An absolute token is a host reference and is
    // confined to the host roots the caller admits. Under the disposable
    // profile the caller admits none, so the durable workspace cannot be
    // reached by naming it absolutely.
    let inside_cwd = containment(&absolute, cwd) == Containment::Inside;
    let cwd_is_host_root = host_roots.contains(&cwd);
    if inside_cwd && (!path.is_absolute() || cwd_is_host_root) {
        return Ok(());
    }
    // Personal directories stay refused even inside an explicit grant, as the
    // path rule refuses them.
    if is_personal_directory(&absolute) || resolved.as_deref().is_some_and(is_personal_directory) {
        return Err(CommandViolation::PersonalDirectory);
    }
    // Containment is both lexical and physical: a link inside an approved
    // root cannot point the command at a path outside it.
    if host_roots
        .iter()
        .any(|root| containment(&absolute, root) == Containment::Inside)
    {
        return Ok(());
    }
    Err(CommandViolation::PathOutsideApprovedRoots)
}

/// The checks that apply to every token, path-like or not.
fn validate_common(token: &str) -> Result<(), CommandViolation> {
    if token.starts_with('~') {
        return Err(CommandViolation::HomeExpansion);
    }
    if token.starts_with(r"\\") || token.starts_with("//") {
        return Err(CommandViolation::UncPath);
    }
    if token.contains("://") {
        return Err(CommandViolation::NetworkAccess);
    }
    if token.split(['/', '\\']).any(|component| component == "..") {
        return Err(CommandViolation::PathTraversal);
    }
    // Secret material is refused by name whether or not the token looks like
    // a path: `id_rsa` and `credentials.json` are as sensitive as the full
    // path that contains them.
    if is_protected_path(Path::new(token)) {
        return Err(CommandViolation::ProtectedPath);
    }
    Ok(())
}

/// The value of an option written `--name=value`, or of an option-like token
/// (`-name:value`, `/name:value`) whose value follows a colon.
fn option_value(token: &str) -> Option<&str> {
    if let Some((_, value)) = token.split_once('=') {
        return Some(value);
    }
    if (token.starts_with('-') || token.starts_with('/'))
        && let Some((_, value)) = token.split_once(':')
    {
        return Some(value);
    }
    None
}

/// Whether a token should be treated as a path rather than a flag or a plain
/// argument.
fn is_path_like(token: &str) -> bool {
    let bytes = token.as_bytes();
    (bytes.len() >= 2 && bytes[1] == b':')
        || token.contains('\\')
        || token.contains('/')
        || token.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::{CommandViolation, validate_command};
    use std::path::PathBuf;

    fn workspace() -> PathBuf {
        PathBuf::from(r"C:\Nirman\sid\p")
    }

    fn check(command: &str) -> Result<(), CommandViolation> {
        let workspace = workspace();
        validate_command(command, &workspace, &[workspace.as_path()])
    }

    #[test]
    fn a_device_install_of_a_workspace_apk_is_allowed() {
        let workspace = PathBuf::from(r"C:\Nirman\sid\p");
        let roots = [workspace.as_path()];
        assert_eq!(
            validate_command(
                r"adb -s emulator-5554 install -r C:\Nirman\sid\p\app\build\outputs\apk\debug\app-debug.apk",
                &workspace,
                &roots
            ),
            Ok(())
        );
        assert_eq!(
            validate_command(
                r"adb -s emulator-5554 shell screencap -p /sdcard/nirman-round-trip.png",
                &workspace,
                &roots
            ),
            Ok(())
        );
        assert_eq!(
            validate_command(
                r"adb -s emulator-5554 pull /sdcard/nirman-round-trip.png C:\Nirman\sid\p\nirman-round-trip.png",
                &workspace,
                &roots
            ),
            Ok(())
        );
        // The remote operand of push is device-side; the local one is not.
        assert_eq!(
            validate_command(
                r"adb -s emulator-5554 push C:\Nirman\sid\p\app-debug.apk /sdcard/Download/app-debug.apk",
                &workspace,
                &roots
            ),
            Ok(())
        );
        // The local operand of pull stays a host path: a device-side reading
        // never leaks onto the host side of the same command.
        assert_eq!(
            validate_command(
                r"adb -s emulator-5554 pull /sdcard/nirman-round-trip.png C:\Windows\evil.png",
                &workspace,
                &roots
            ),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
    }

    #[test]
    fn ordinary_project_commands_pass() {
        assert_eq!(check("cargo test -p nirman-policy"), Ok(()));
        assert_eq!(check("./gradlew assembleDebug"), Ok(()));
        assert_eq!(check(r"java -jar C:\Nirman\sid\p\tools\a.jar"), Ok(()));
        assert_eq!(check("git status --short"), Ok(()));
    }

    #[test]
    fn empty_commands_are_refused() {
        assert_eq!(check(""), Err(CommandViolation::Empty));
        assert_eq!(check("   "), Err(CommandViolation::Empty));
    }

    #[test]
    fn shell_chaining_is_refused() {
        for command in [
            "cargo test; rm -rf .",
            "cargo test && rm -rf .",
            "cargo test || true",
            "cat file | sh",
            "echo x > file",
            "echo x < file",
            "echo `whoami`",
            "echo $(whoami)",
            "echo %PATH%",
            "echo ^& del file",
        ] {
            assert_eq!(
                check(command),
                Err(CommandViolation::ShellChaining),
                "command: {command}"
            );
        }
    }

    #[test]
    fn traversal_is_refused() {
        for command in [
            "cat ../secret",
            r"type ..\secret",
            "cat src/../../secret",
            "cat ..",
            r"type C:\Nirman\sid\p\..\..\secret",
        ] {
            assert_eq!(
                check(command),
                Err(CommandViolation::PathTraversal),
                "command: {command}"
            );
        }
    }

    #[test]
    fn paths_outside_the_workspace_are_refused() {
        assert_eq!(
            check(r"type C:\Windows\System32\config\SAM"),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
        assert_eq!(
            check("cat /etc/passwd"),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
    }

    #[test]
    fn unc_and_home_paths_are_refused() {
        assert_eq!(
            check(r"type \\server\share\file"),
            Err(CommandViolation::UncPath)
        );
        assert_eq!(
            check("cat ~/.ssh/id_rsa"),
            Err(CommandViolation::HomeExpansion)
        );
    }

    #[test]
    fn network_endpoints_are_refused() {
        assert_eq!(
            check("curl https://example.com/payload"),
            Err(CommandViolation::NetworkAccess)
        );
        assert_eq!(
            check("git clone http://example.com/repo.git"),
            Err(CommandViolation::NetworkAccess)
        );
    }

    #[test]
    fn control_characters_are_refused() {
        assert_eq!(
            check("cargo test\nrm -rf ."),
            Err(CommandViolation::ControlCharacter)
        );
    }

    #[test]
    fn a_granted_root_is_allowed() {
        let workspace = workspace();
        let grant = PathBuf::from(r"D:\approved");
        assert_eq!(
            validate_command(
                r"type D:\approved\input.txt",
                &workspace,
                &[workspace.as_path(), grant.as_path()]
            ),
            Ok(())
        );
    }

    #[test]
    fn an_empty_host_root_set_confines_commands_to_the_working_directory() {
        let workspace = workspace();
        // An absolute host path is refused when the caller admits no host
        // root, even the workspace itself.
        assert_eq!(
            validate_command(r"type C:\Nirman\sid\p\input.txt", &workspace, &[]),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
        // A relative token is interpreted against the working directory.
        assert_eq!(
            validate_command("./gradlew assembleDebug", &workspace, &[]),
            Ok(())
        );
    }

    #[test]
    fn personal_directories_are_refused_even_inside_a_grant() {
        let workspace = workspace();
        let grant = PathBuf::from(r"C:\Users\pavan");
        assert_eq!(
            validate_command(
                r"type C:\Users\pavan\Documents\notes.txt",
                &workspace,
                &[workspace.as_path(), grant.as_path()]
            ),
            Err(CommandViolation::PersonalDirectory)
        );
    }

    #[test]
    fn protected_paths_are_refused_even_inside_a_grant() {
        let workspace = workspace();
        let grant = PathBuf::from(r"C:\Users\pavan");
        let roots = [workspace.as_path(), grant.as_path()];
        // The exact confirmed gap: a grant on the home directory must not
        // authorize the SSH private key inside it.
        assert_eq!(
            validate_command(r"type C:\Users\pavan\.ssh\id_rsa", &workspace, &roots),
            Err(CommandViolation::ProtectedPath)
        );
        for command in [
            r"type C:\Users\pavan\.ssh\id_rsa",
            r"type C:\Users\pavan\AppData\Roaming\Microsoft\Credentials\abc",
            "type .env",
            "type .env.local",
            "cat id_rsa",
            "cat id_ed25519",
            "openssl x509 -in server.pem",
            "keytool -list -keystore release.jks",
            "cat .npmrc",
        ] {
            assert_eq!(
                validate_command(command, &workspace, &roots),
                Err(CommandViolation::ProtectedPath),
                "command: {command}"
            );
        }
        // An ordinary path inside the grant still passes.
        assert_eq!(
            validate_command(r"type C:\Users\pavan\project\notes.txt", &workspace, &roots),
            Ok(())
        );
    }

    #[test]
    fn absolute_paths_in_option_values_are_validated() {
        assert_eq!(
            check(r"tool --output=C:\Windows\x"),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
        assert_eq!(
            check(r"tool --output=C:\Windows\System32\config\SAM"),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
        assert_eq!(
            check(r"tool /OUT:C:\Windows\x"),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
        assert_eq!(
            check(r"tool --output=..\secret"),
            Err(CommandViolation::PathTraversal)
        );
        assert_eq!(
            check(r"tool --output=C:\Windows\.ssh\id_rsa"),
            Err(CommandViolation::ProtectedPath)
        );
        assert_eq!(
            check(r#"tool --output="C:\Windows\x""#),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
        // Values that stay inside the workspace are still allowed.
        assert_eq!(
            check(r"tool --output=C:\Nirman\sid\p\build\out.txt"),
            Ok(())
        );
        assert_eq!(check("tool --output=build/out.txt"), Ok(()));
        assert_eq!(check("-Dorg.gradle.jvmargs=-Xmx2g"), Ok(()));
        // An ordinary path that merely contains `=` is still a path.
        assert_eq!(
            check(r"type C:\Windows\evil=x.txt"),
            Err(CommandViolation::PathOutsideApprovedRoots)
        );
        assert_eq!(check(r"type C:\Nirman\sid\p\a=b.txt"), Ok(()));
    }
}
