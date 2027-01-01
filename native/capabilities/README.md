# No capability files

The app adds its capabilities at run time, each for its own origin only (see
`native/src/lib.rs`). `tauri-build` still watches this directory. Keep it:
while it is missing, every Cargo command compiles `croffle-native` again.
