/// Flags representing various properties of a type union.
///
/// This replaces individual boolean fields with a compact 32-bit representation.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UnionFlags(u32);

impl UnionFlags {
    /// Indicates the union had a template type at some point.
    pub const HAD_TEMPLATE: UnionFlags = UnionFlags(1 << 0);
    /// Indicates the value is passed by reference.
    pub const BY_REFERENCE: UnionFlags = UnionFlags(1 << 1);
    /// Indicates no references exist to this type.
    pub const REFERENCE_FREE: UnionFlags = UnionFlags(1 << 2);
    /// Indicates the type may be undefined due to a try block.
    pub const POSSIBLY_UNDEFINED_FROM_TRY: UnionFlags = UnionFlags(1 << 3);
    /// Indicates the type may be undefined.
    pub const POSSIBLY_UNDEFINED: UnionFlags = UnionFlags(1 << 4);
    /// Indicates nullable issues should be ignored for this type.
    pub const IGNORE_NULLABLE_ISSUES: UnionFlags = UnionFlags(1 << 5);
    /// Indicates falsable issues should be ignored for this type.
    pub const IGNORE_FALSABLE_ISSUES: UnionFlags = UnionFlags(1 << 6);
    /// Indicates the type came from a template default value.
    pub const FROM_TEMPLATE_DEFAULT: UnionFlags = UnionFlags(1 << 7);
    /// Indicates the type has been populated with codebase information.
    pub const POPULATED: UnionFlags = UnionFlags(1 << 8);
    /// Indicates the null in this union came from nullsafe short-circuit.
    pub const NULLSAFE_NULL: UnionFlags = UnionFlags(1 << 9);
    /// Indicates this union fills an omitted template argument that has no declared default.
    pub const FROM_UNSPECIFIED_TEMPLATE: UnionFlags = UnionFlags(1 << 10);
    /// On a keyed array's extra-key union, retain ConstantArrayType source kind after its last
    /// explicit field is removed. A generic array's asserted offsets are not constant-shape fields.
    pub const CONSTANT_ARRAY_KEY: UnionFlags = UnionFlags(1 << 11);
    /// PHPStan's explicitly specified bottom, distinct from a computed impossible type.
    pub const EXPLICIT_NEVER: UnionFlags = UnionFlags(1 << 12);
    /// The explicit bottom also has NonAcceptingNeverType's acceptance contract.
    pub const NON_ACCEPTING_NEVER: UnionFlags = UnionFlags(1 << 13);
    /// Indicates the type, or a type it was derived from, was declared in a docblock.
    pub const FROM_DOCBLOCK: UnionFlags = UnionFlags(1 << 14);
    /// Pun: on a known entry of a template-keyed array, the entry was asserted by `isset()`, `??` or
    /// `array_key_exists()`, so its key is one of the template's keys (PHPStan's `hasOffsetValue()`).
    pub const TEMPLATE_KEY_OFFSET: UnionFlags = UnionFlags(1 << 15);
    /// Pun: the value type of an array that stands for too many array shapes (PHPStan's `oversized-array`), read as a
    /// benevolent union at an offset.
    pub const OVERSIZED_ARRAY_VALUE: UnionFlags = UnionFlags(1 << 16);
    /// Pun: a `mixed` that stands for a union with a template nothing has bound yet, which PHPStan doesn't take for a
    /// `mixed` in arithmetic.
    pub const UNBOUND_TEMPLATE_UNION: UnionFlags = UnionFlags(1 << 17);
    /// Pun: an array that stands for a `mixed` whose offset `isset()` found, which PHPStan still takes for a `mixed`.
    pub const ISSET_MIXED: UnionFlags = UnionFlags(1 << 18);
}

impl UnionFlags {
    #[inline]
    #[must_use]
    pub const fn empty() -> Self {
        UnionFlags(0)
    }

    #[inline]
    pub const fn insert(&mut self, flag: UnionFlags) {
        self.0 |= flag.0;
    }

    #[inline]
    pub const fn set(&mut self, flag: UnionFlags, value: bool) {
        if value {
            self.insert(flag);
        } else {
            self.0 &= !flag.0;
        }
    }

    #[inline]
    #[must_use]
    pub const fn contains(self, flag: UnionFlags) -> bool {
        (self.0 & flag.0) == flag.0
    }

    #[inline]
    #[must_use]
    pub const fn union(&self, other: UnionFlags) -> UnionFlags {
        UnionFlags(self.0 | other.0)
    }

    #[inline]
    #[must_use]
    pub const fn intersection(&self, other: UnionFlags) -> UnionFlags {
        UnionFlags(self.0 & other.0)
    }
}

impl std::ops::BitAnd for UnionFlags {
    type Output = Self;

    #[inline]
    fn bitand(self, rhs: Self) -> Self::Output {
        UnionFlags(self.0 & rhs.0)
    }
}

impl std::ops::Not for UnionFlags {
    type Output = Self;

    #[inline]
    fn not(self) -> Self::Output {
        UnionFlags(!self.0)
    }
}
