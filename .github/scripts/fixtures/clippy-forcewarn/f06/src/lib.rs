//! Seeded form 06.
macro_rules! wrap {
    ($l:ident, $i:item) => {
        #[allow(clippy::$l)]
        $i
    };
}
wrap!(disallowed_methods, pub fn f() -> String { String::new() });
