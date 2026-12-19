//! Generates the Rust types for the protobuf schema with prost.
//!
//! Uses the protoc binary vendored by `protoc-bin-vendored`, so no system
//! protoc is needed.

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let protoc = protoc_bin_vendored::protoc_bin_path()?;
    prost_build::Config::new()
        .protoc_executable(protoc)
        .compile_protos(&["croffle/v1/envelope.proto"], &["."])?;
    Ok(())
}
