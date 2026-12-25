//! A stack can be as small as 1 MiB, for example in the main thread on Windows. So what follows the levels
//! of a schema gets a larger one if the rest of the stack may not be enough.

/// Runs one level of a recursion over a schema.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn with_stack<T>(one_level: impl FnOnce() -> T) -> T {
    stacker::maybe_grow(256 * 1024, 2 * 1024 * 1024, one_level)
}

/// Runs something that goes through all levels of a schema at once, for example to copy it.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn with_large_stack<T>(all_levels: impl FnOnce() -> T) -> T {
    stacker::maybe_grow(2 * 1024 * 1024, 4 * 1024 * 1024, all_levels)
}

#[cfg(target_family = "wasm")]
pub(crate) fn with_stack<T>(one_level: impl FnOnce() -> T) -> T {
    one_level()
}

#[cfg(target_family = "wasm")]
pub(crate) fn with_large_stack<T>(all_levels: impl FnOnce() -> T) -> T {
    all_levels()
}
