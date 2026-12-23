//! A helper for closed token vocabularies.
//!
//! Canonical enumerations are declared with their exact document tokens so a
//! token can never drift from the specification it transcribes. The helper
//! generates `ALL`, `as_str`, `parse`, `Display`, and per-variant serde renames
//! from one declaration; it defines no state machine of its own.

macro_rules! token_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $(
                $(#[$variant_meta:meta])*
                $variant:ident => $token:literal
            ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        $vis enum $name {
            $(
                $(#[$variant_meta])*
                #[doc = concat!("Canonical token `", $token, "`.")]
                #[serde(rename = $token)]
                $variant,
            )+
        }

        impl $name {
            /// Every member of the closed set, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The canonical token, exactly as the owning document spells it.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $token),+
                }
            }

            /// Parse a canonical token.
            pub fn parse(token: &str) -> Option<Self> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|value| value.as_str() == token)
            }
        }

        impl Default for $name {
            /// The first declared member.
            ///
            /// This is a construction convenience for field-list records, not
            /// a decision: a default record is never evidence, approval, or
            /// completion, and no authority may read it as such.
            fn default() -> Self {
                Self::ALL[0]
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}
