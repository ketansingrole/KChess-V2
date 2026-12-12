#[macro_export]
macro_rules! union {
    ($(#[$meta:meta])* $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident = $wire:literal),+ $(,)?
    }) => {
        $crate::union!(@declare [::serde::Deserialize] $(#[$meta])* $name {
            $($(#[$variant_meta])* $variant = $wire),+
        });
    };
    ($(#[$meta:meta])* $name:ident refused $refused:path {
        $($(#[$variant_meta:meta])* $variant:ident = $wire:literal),+ $(,)?
    }) => {
        $crate::union!(@declare [] $(#[$meta])* $name {
            $($(#[$variant_meta])* $variant = $wire),+
        });

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(sent: D) -> Result<Self, D::Error> {
                $crate::named::key_or(sent, $refused)
            }
        }
    };
    ($(#[$meta:meta])* $name:ident refused {
        $($(#[$variant_meta:meta])* $variant:ident = $wire:literal),+ $(,)?
    }) => {
        $crate::union!(@declare [] $(#[$meta])* $name {
            $($(#[$variant_meta])* $variant = $wire),+
        });

        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D: ::serde::Deserializer<'de>>(sent: D) -> Result<Self, D::Error> {
                $crate::named::listed_key(sent, &[$($wire),+])
            }
        }
    };
    (@declare [$($deserialize:path)?] $(#[$meta:meta])* $name:ident {
        $($(#[$variant_meta:meta])* $variant:ident = $wire:literal),+
    }) => {
        #[derive(
            ::serde::Serialize, $($deserialize,)? Debug, Clone, Copy, PartialEq, Eq,
            PartialOrd, Ord, Hash, schemars::JsonSchema)]
        $(#[$meta])*
        pub enum $name {
            $($(#[$variant_meta])* #[serde(rename = $wire)] $variant,)+
        }

        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $wire,)+
                }
            }

            pub fn from_key(key: &str) -> Option<$name> {
                match key {
                    $($wire => Some($name::$variant),)+
                    _ => None,
                }
            }
        }

        impl $crate::named::WireKey for $name {
            fn from_key(key: &str) -> Option<$name> {
                $name::from_key(key)
            }

            fn as_str(self) -> &'static str {
                $name::as_str(self)
            }
        }
    };
}

#[macro_export]
macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident, $konst:ident {
        $($(#[$variant_meta:meta])* $variant:ident = $wire:literal),+ $(,)?
    }) => {
        $crate::union!($(#[$meta])* $name { $($(#[$variant_meta])* $variant = $wire),+ });
        pub const $konst: &[&str] = &[$($wire),+];
    };
    ($(#[$meta:meta])* $name:ident, $konst:ident refused $($refused:path)? {
        $($(#[$variant_meta:meta])* $variant:ident = $wire:literal),+ $(,)?
    }) => {
        $crate::union!($(#[$meta])* $name refused $($refused)? { $($(#[$variant_meta])* $variant = $wire),+ });
        pub const $konst: &[&str] = &[$($wire),+];
    };
}
