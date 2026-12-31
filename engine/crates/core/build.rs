// `sqlx::migrate!` embeds engine/migrations at compile time; rebuild when a
// migration is added, changed, or removed even if no Rust file changed.
fn main() {
    println!("cargo:rerun-if-changed=../../migrations");
}
