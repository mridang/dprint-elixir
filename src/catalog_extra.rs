//! Extra combinations.
#![allow(dead_code, unused_variables, clippy::all)]

/// Extra items.
pub mod ex {
    /// Struct whose Clone impl is removed.
    pub struct ManualClone;

    impl Clone for ManualClone {
        fn clone(&self) -> Self {
            ManualClone
        }
    }
    mod inner {
        /// Type that is re-exported under an alias.
        pub struct Aliased;
    }
    pub use self::inner::Aliased as OldAlias;
    /// Struct whose associated constant is removed.
    pub struct Assoc;

    impl Assoc {
        /// Constant that is removed.
        pub const GONE: u32 = 1;
        /// Associated function that becomes a method.
        pub fn new() -> Assoc {
            Assoc
        }
        /// Method that becomes an associated function.
        pub fn make(&self) -> u32 {
            1
        }
    }
    /// Trait that gains a generic method.
    pub trait DynSafe {
        /// The method.
        fn m(&self);
    }
    /// Enum whose discriminant changes.
    #[repr(u8)]
    pub enum Disc {
        /// The a.
        A = 1,
    }
    /// Struct whose fields change.
    pub struct Fields {
        /// Optional becomes required.
        pub opt: Option<u32>,
        /// Array length changes.
        pub arr: [u8; 4],
    }
    /// Closure parameter changes.
    pub fn closure(f: impl Fn(u32)) {}
    /// Slice element changes.
    pub fn slice(a: &[u32]) {}
    /// Trait object gains Send.
    pub fn dynbox(a: Box<dyn Fn()>) {}
    /// Function that becomes hidden.
    pub fn to_hidden() {}
    /// Trait whose default type parameter is removed.
    pub trait Defaulted<T = u32> {}
    /// Alias whose target changes.
    pub type Res<T> = Result<T, String>;
}
