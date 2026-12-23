//! The per-user roots of build spec §79.14 and technical architecture §49.4, and
//! the Windows account SID hash they are keyed by.
//!
//! `C:\Nirman\<sid8>\` is the single per-user root: `p\` holds project
//! workspaces and `tc\` holds the provisioned toolchain. The path contains no
//! username and is never under the user profile, Desktop, or a synced folder, so
//! two Windows accounts never share a root and no workspace path depends on a
//! profile directory whose location a sync client can move.

use sha2::{Digest, Sha256};

/// The fixed root drive and directory of BS §79.14.
pub const NIRMAN_ROOT: &str = r"C:\Nirman";

/// The workspace subtree under the per-user root.
pub const PROJECT_SUBTREE: &str = "p";

/// The toolchain subtree under the per-user root.
pub const TOOLCHAIN_SUBTREE: &str = "tc";

/// The length of an identifier: eight lowercase hex characters (BS §79.14).
pub const ID_LENGTH: usize = 8;

/// `C:\Nirman\<sid8>\`, where `<sid8>` is the first eight lowercase hex
/// characters of the SHA-256 of the invoking Windows account SID.
pub fn user_root(sid: &str) -> String {
    format!("{NIRMAN_ROOT}\\{}\\", sid8(sid))
}

/// `C:\Nirman\<sid8>\p\`, the workspace root of the invoking account.
pub fn workspace_root(sid: &str) -> String {
    format!("{NIRMAN_ROOT}\\{}\\{PROJECT_SUBTREE}\\", sid8(sid))
}

/// `C:\Nirman\<sid8>\tc\`, the provisioned toolchain root of the invoking
/// account (TA §49.4).
pub fn toolchain_root(sid: &str) -> String {
    format!("{NIRMAN_ROOT}\\{}\\{TOOLCHAIN_SUBTREE}\\", sid8(sid))
}

/// `C:\Nirman\<sid8>\p\<project_id>\`, the workspace of one project.
pub fn project_root(sid: &str, project_id: &str) -> String {
    format!("{}{project_id}\\", workspace_root(sid))
}

/// The first eight lowercase hex characters of the SHA-256 of `sid`.
pub fn sid8(sid: &str) -> String {
    hex(&Sha256::digest(
        sid.trim()
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<u8>>(),
    ))[..ID_LENGTH]
        .to_string()
}

/// A byte slice as lowercase hexadecimal, two characters a byte.
pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// Whether `value` is exactly eight lowercase hex characters.
pub fn is_id(value: &str) -> bool {
    value.len() == ID_LENGTH
        && value
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_root_holds_no_username_and_is_not_under_a_profile() {
        let root = user_root("S-1-5-21-1111111111-2222222222-3333333333-1001");
        assert!(root.starts_with(r"C:\Nirman\"), "{root}");
        assert!(root.ends_with(r"\"), "the root is a directory: {root}");
        let lowered = root.to_ascii_lowercase();
        assert!(!lowered.contains("users"), "{root}");
        assert!(!lowered.contains("desktop"), "{root}");
        assert!(!lowered.contains("onedrive"), "{root}");
        let segment = root[r"C:\Nirman\".len()..root.len() - 1].to_string();
        assert!(
            is_id(&segment),
            "the account segment is an eight-character id: {segment}"
        );
    }

    #[test]
    fn the_two_accounts_never_share_a_root() {
        let first = workspace_root("S-1-5-21-1111111111-2222222222-3333333333-1001");
        let second = workspace_root("S-1-5-21-1111111111-2222222222-3333333333-1002");
        assert_ne!(first, second);
        // The hash is deterministic: the same SID always yields the same root.
        assert_eq!(
            first,
            workspace_root("S-1-5-21-1111111111-2222222222-3333333333-1001")
        );
    }

    #[test]
    fn the_workspace_and_toolchain_subtrees_are_distinct_siblings() {
        let sid = "S-1-5-21-1-2-3-1001";
        let workspaces = workspace_root(sid);
        let toolchain = toolchain_root(sid);
        assert!(workspaces.ends_with(r"\p\"), "{workspaces}");
        assert!(toolchain.ends_with(r"\tc\"), "{toolchain}");
        assert_ne!(workspaces, toolchain);
        let project = project_root(sid, "4f9c1d2e-0000-4000-8000-000000000001");
        assert!(project.starts_with(&workspaces), "{project}");
    }

    #[test]
    fn a_workspace_root_is_short_enough_for_a_generated_project() {
        // BS §79.14 exists because a deep project path can exceed 260 characters.
        let root = project_root("S-1-5-21-1111111111-2222222222-3333333333-1001", "01234567");
        assert!(root.len() < 40, "{root} is {} characters", root.len());
    }

    #[test]
    fn sid8_is_stable_and_eight_lowercase_hex_characters() {
        let first = sid8("S-1-5-21-1-2-3-1001");
        assert_eq!(first, sid8("S-1-5-21-1-2-3-1001"));
        assert!(is_id(&first), "{first}");
        assert_eq!(sid8(" S-1-5-21-1-2-3-1001 "), first, "the SID is trimmed");
        assert_ne!(first, sid8("S-1-5-21-1-2-3-1002"));
    }
}
