//! Fixtures for the breaking change catalog.
#![allow(dead_code, unused_variables, clippy::all)]

/// Removals.
pub mod rem {
    /// Function that is removed.
    pub fn gone_fn() {}

    /// Struct that is removed.
    pub struct GoneStruct;

    /// Enum that is removed.
    pub enum GoneEnum {
        /// The a.
        A,
    }

    /// Trait that is removed.
    pub trait GoneTrait {}

    /// Constant that is removed.
    pub const GONE_CONST: u32 = 1;

    /// Static that is removed.
    pub static GONE_STATIC: u32 = 1;

    /// Alias that is removed.
    pub type GoneAlias = u32;

    /// Module that is removed.
    pub mod gone_mod {
        /// Function in the removed module.
        pub fn inner() {}
    }

    /// Macro that is removed.
    #[macro_export]
    macro_rules! gone_macro {
        () => {};
    }

    /// Struct whose field is removed.
    pub struct Fields {
        /// Field that is removed.
        pub gone_field: u32,
        /// Field that stays.
        pub stays: u32,
    }

    /// Enum whose variant is removed.
    pub enum Variants {
        /// Variant that is removed.
        Gone,
        /// Variant that stays.
        Stays,
    }

    /// Trait whose method is removed.
    pub trait Methods {
        /// Method that is removed.
        fn gone_method(&self);
        /// Method that stays.
        fn stays(&self);
    }

    /// Struct whose method is removed.
    pub struct Inherent;

    impl Inherent {
        /// Method that is removed.
        pub fn gone(&self) {}
        /// Method that stays.
        pub fn stays(&self) {}
    }

    /// Function that is renamed.
    pub fn old_name() {}
}

/// Signatures.
pub mod sig {
    /// Parameter type changes.
    pub fn param_type(a: u32) -> u32 {
        a
    }
    /// Parameter is added.
    pub fn add_param(a: u32) -> u32 {
        a
    }
    /// Parameter is removed.
    pub fn rm_param(a: u32, b: u32) -> u32 {
        a + b
    }
    /// Return type changes.
    pub fn ret_type() -> u32 {
        1
    }
    /// Parameters are swapped.
    pub fn swap(a: u32, b: &str) {}
    /// Argument-position impl Trait is tightened.
    pub fn impl_arg(a: impl Clone) {}
    /// Return-position impl Trait changes its item type.
    pub fn impl_ret() -> impl Iterator<Item = u32> {
        vec![1u32].into_iter()
    }
    /// Shared reference becomes mutable.
    pub fn ref_to_mut(a: &u32) {}
    /// Return becomes optional.
    pub fn ret_option() -> u32 {
        1
    }
    /// Error type changes.
    pub fn ret_result() -> Result<u32, String> {
        Ok(1)
    }
    /// Owned parameter becomes a reference.
    pub fn by_value(a: String) -> usize {
        a.len()
    }
    /// Struct with receivers that change.
    pub struct Recv;

    impl Recv {
        /// Receiver becomes mutable.
        pub fn recv(&self) -> u32 {
            1
        }
        /// Receiver becomes by value.
        pub fn recv2(&self) {}
        /// Receiver becomes a reference.
        pub fn recv3(self) {}
    }
    /// Type parameter gains a bound.
    pub fn generic_bound<T>(a: T) {}
}

/// Qualifiers, generics and lifetimes.
pub mod qual {
    /// Loses const.
    pub const fn to_non_const() -> u32 {
        1
    }
    /// Gains const.
    pub fn to_const() -> u32 {
        1
    }
    /// Loses async.
    pub async fn to_sync() -> u32 {
        1
    }
    /// Gains async.
    pub fn to_async() -> u32 {
        1
    }
    /// Becomes unsafe.
    pub fn to_unsafe() {}
    /// Stops being unsafe.
    pub unsafe fn to_safe() {}
    /// Stops being extern C.
    pub extern "C" fn to_rust_abi() {}
    /// Struct that gains a type parameter.
    pub struct G1;
    /// Struct that loses a type parameter.
    pub struct G2<T>(pub T);
    /// Struct whose type parameter gains a bound.
    pub struct G3<T>(pub T);
    /// Struct whose type parameter loses a bound.
    pub struct G4<T: Clone>(pub T);
    /// Struct whose where clause tightens.
    pub struct G5<T>(pub T)
    where
        T: Sized;
    /// Struct whose type parameter loses its default.
    pub struct G6<T = u32>(pub T);
    /// Struct whose const parameter changes type.
    pub struct G7<const N: usize>;
    /// Struct that loses a lifetime parameter.
    pub struct G8<'a>(pub &'a str);
}

/// Types, fields and variants.
pub mod ty {
    /// Struct whose field type changes.
    pub struct FieldType {
        /// The field.
        pub a: u32,
    }
    /// Struct that gains a public field.
    pub struct FieldAdded {
        /// The field.
        pub a: u32,
    }
    /// Struct whose field becomes private.
    pub struct FieldPrivate {
        /// The field.
        pub a: u32,
    }
    /// Tuple struct whose field type changes.
    pub struct TupleType(pub u32);
    /// Tuple struct that gains a field.
    pub struct TupleAdded(pub u32);
    /// Unit struct that gains fields.
    pub struct UnitToBraced;
    /// Struct that becomes an enum.
    pub struct StructToEnum {
        /// The field.
        pub a: u32,
    }
    /// Enum that gains a variant.
    pub enum VariantAdded {
        /// The a.
        A,
    }
    /// Enum whose variant field type changes.
    pub enum VariantFieldType {
        /// The a.
        A(u32),
    }
    /// Enum whose unit variant gains data.
    pub enum VariantToTuple {
        /// The a.
        A,
    }
    /// Enum whose tuple variant becomes struct-like.
    pub enum VariantToStruct {
        /// The a.
        A(u32),
    }
    /// Enum whose variant gains a field.
    pub enum VariantFieldAdded {
        /// The a.
        A(u32),
    }
    /// Struct that becomes non-exhaustive.
    pub struct NonExhStruct {
        /// The field.
        pub a: u32,
    }
    /// Enum that becomes non-exhaustive.
    pub enum NonExhEnum {
        /// The a.
        A,
    }
    /// Struct that stops being non-exhaustive.
    #[non_exhaustive]
    pub struct NonExhRemoved {
        /// The field.
        pub a: u32,
    }
}

/// Traits.
pub mod tr {
    /// Trait that gains a required method.
    pub trait ReqMethod {}
    /// Trait that gains a provided method.
    pub trait ProvMethod {}
    /// Trait that gains an associated type.
    pub trait AssocType {}
    /// Trait that gains an associated constant.
    pub trait AssocConst {}
    /// Trait that gains a supertrait.
    pub trait SuperAdded {}
    /// Trait that loses a supertrait.
    pub trait SuperRemoved: Clone {}
    /// Trait whose method gains a default.
    pub trait DefaultAdded {
        /// The method.
        fn m(&self);
    }
    /// Trait whose method loses its default.
    pub trait DefaultRemoved {
        /// The method.
        fn m(&self) {}
    }
    /// Trait that becomes unsafe.
    pub trait BecomesUnsafe {}
    /// Trait whose associated type bound changes.
    pub trait AssocBound {
        /// The type.
        type T: Clone;
    }
    /// Trait that gains a type parameter.
    pub trait GenericAdded {}
    /// Trait whose method receiver changes.
    pub trait Receiver {
        /// The method.
        fn m(&self);
    }
    /// Trait whose method return changes.
    pub trait ReturnType {
        /// The method.
        fn m(&self) -> u32;
    }
    /// Trait whose method gains a parameter.
    pub trait ParamAdded {
        /// The method.
        fn m(&self);
    }
    /// Trait whose associated constant changes type.
    pub trait ConstType {
        /// The constant.
        const C: u32;
    }
}

/// Attributes, visibility, re-exports and features.
pub mod vis {
    /// Struct that loses Clone.
    #[derive(Clone)]
    pub struct DeriveClone;
    /// Struct that loses PartialEq.
    #[derive(PartialEq)]
    pub struct DeriveEq;
    /// Struct that gains Debug.
    pub struct DeriveAdded;
    /// Struct that loses Display.
    pub struct ImplDisplay;

    impl std::fmt::Display for ImplDisplay {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            Ok(())
        }
    }
    /// Struct that gains Display.
    pub struct ImplAdded;
    /// Function that becomes crate-private.
    pub fn to_crate() {}
    /// Function that becomes public.
    pub(crate) fn to_pub() {}
    /// Module that becomes private.
    pub mod to_private_mod {
        /// Function in the module.
        pub fn inner() {}
    }
    mod hidden {
        /// Type that is re-exported.
        pub struct Reexported;
    }
    pub use self::hidden::Reexported;
    /// Enum that loses its repr.
    #[repr(u8)]
    pub enum Repr {
        /// The a.
        A = 1,
    }
    /// Function that becomes deprecated.
    pub fn deprecated() {}
    /// Function that gains must_use.
    pub fn must_use() -> u32 {
        1
    }
    /// Function that moves behind a feature.
    pub fn featured() {}
    /// Module that receives a moved function.
    pub mod new_home {}
    /// Function that moves to another module.
    pub fn moved() {}
    /// Constant whose value changes.
    pub const VALUE: u32 = 1;
    /// Constant whose type changes.
    pub const TYPED: u32 = 1;
}

/// Changes that are not breaking.
pub mod safe {
    /// Struct that is new.
    pub struct NewStruct;
    /// Enum that is new.
    pub enum NewEnum {
        /// The a.
        A,
    }
    /// Trait that is new.
    pub trait NewTrait {}
    /// Constant that is new.
    pub const NEW_CONST: u32 = 1;
    /// Function that is unchanged.
    pub fn anchor() {}
    /// Function that is new.
    pub fn added() {}
    /// Function that becomes const.
    pub const fn to_const() -> u32 {
        1
    }
    /// Function that stops being unsafe.
    pub fn to_safe() {}
    /// Struct whose bound is removed.
    pub struct Unbound<T>(pub T);
    /// Function whose doc has new words.
    pub fn doc() {}
    /// Function whose parameter is renamed.
    pub fn rename(fresh: u32) {}
    /// Struct that gains Debug.
    #[derive(Debug)]
    pub struct Derived;
    /// Function that becomes deprecated.
    #[deprecated]
    pub fn deprecated() {}
    /// Non-exhaustive enum that gains a variant.
    #[non_exhaustive]
    pub enum Open {
        /// The a.
        A,
        /// The b.
        B,
    }
    /// Function that becomes public.
    pub(crate) fn hidden() {}
    /// Trait that gains a provided method.
    pub trait Prov {
        /// New method.
        fn m(&self) {}
    }
    /// Struct that gains a method.
    pub struct Methods;

    impl Methods {
        /// New method.
        pub fn m(&self) {}
    }
    /// Struct that gains an impl.
    pub struct Impls;
}
