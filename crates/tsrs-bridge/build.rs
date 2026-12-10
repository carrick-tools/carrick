// N-API link setup (macOS needs `-undefined dynamic_lookup`, Linux resolves the
// N-API symbols from the Node process that loads the addon). Only for the
// addon build; a plain `cargo test` has no N-API host to link against.
fn main() {
    #[cfg(feature = "addon")]
    napi_build::setup();
}
