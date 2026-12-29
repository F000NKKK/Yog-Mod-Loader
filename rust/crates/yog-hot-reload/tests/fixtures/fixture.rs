// Compiled at test time via `rustc --crate-type cdylib` (see
// tests/hot_reload.rs) — a throwaway native library standing in for a
// mod's compiled artifact.

#[no_mangle]
pub extern "C" fn fixture_version() -> i64 {
    1
}

static CLOSES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[no_mangle]
pub extern "C" fn fixture_close() -> usize {
    CLOSES.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}
