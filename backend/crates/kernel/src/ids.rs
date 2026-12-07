//! Typed identifiers. Each entity has exactly one ID exposed to clients (ADR-0005 rule 3),
//! a UUID wrapped in its own type so a `UserId` can never be passed where a `TenantId` is expected.

/// Declares a UUID-backed identifier type. New IDs are UUIDv7 (time-ordered, index friendly).
/// Modules use this macro for their own entity IDs.
#[macro_export]
macro_rules! typed_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name($crate::__private::uuid::Uuid);

        // Serialized as the bare UUID string (written by hand so callers need no serde dependency).
        impl $crate::__private::serde::Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> ::std::result::Result<S::Ok, S::Error>
            where
                S: $crate::__private::serde::Serializer,
            {
                $crate::__private::serde::Serialize::serialize(&self.0, serializer)
            }
        }

        impl<'de> $crate::__private::serde::Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> ::std::result::Result<Self, D::Error>
            where
                D: $crate::__private::serde::Deserializer<'de>,
            {
                <$crate::__private::uuid::Uuid as $crate::__private::serde::Deserialize>::deserialize(
                    deserializer,
                )
                .map(Self)
            }
        }

        // Deliberately NO `Default`: a defaulted ID would silently invent a new tenant/user
        // (e.g. via `#[derive(Default)]` or `unwrap_or_default()`), a tenant-isolation hazard.
        impl $name {
            /// A new, time-ordered (v7) identifier. Only for creating a NEW entity.
            pub fn generate() -> Self {
                Self($crate::__private::uuid::Uuid::now_v7())
            }

            pub const fn from_uuid(value: $crate::__private::uuid::Uuid) -> Self {
                Self(value)
            }

            pub const fn as_uuid(&self) -> &$crate::__private::uuid::Uuid {
                &self.0
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                ::std::fmt::Display::fmt(&self.0, f)
            }
        }

        impl ::std::str::FromStr for $name {
            type Err = $crate::__private::uuid::Error;

            fn from_str(value: &str) -> ::std::result::Result<Self, Self::Err> {
                $crate::__private::uuid::Uuid::parse_str(value).map(Self)
            }
        }
    };
}

typed_id!(
    /// A tenant (one subscribing company). Every tenant-owned row carries it (ADR-0002).
    ///
    /// There is no `Default`, so a tenant can never be invented by accident:
    /// ```compile_fail
    /// let _ = kernel::TenantId::default();
    /// ```
    TenantId
);

typed_id!(
    /// A user account (login identity), not an employee record.
    UserId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_ids_are_v7_and_distinct() {
        let a = TenantId::generate();
        let b = TenantId::generate();
        assert_ne!(a, b);
        assert_eq!(a.as_uuid().get_version_num(), 7);
    }

    #[test]
    fn round_trips_through_string_and_json() {
        let id = UserId::generate();
        let parsed: UserId = id.to_string().parse().unwrap();
        assert_eq!(parsed, id);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{id}\""));
        assert_eq!(serde_json::from_str::<UserId>(&json).unwrap(), id);
    }

    #[test]
    fn rejects_malformed_ids() {
        assert!("not-a-uuid".parse::<TenantId>().is_err());
    }
}
