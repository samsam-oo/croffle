//! Generates the Rust types for the protobuf schema with prost.
//!
//! Uses the protoc binary vendored by `protoc-bin-vendored`, so no system
//! protoc is needed. `NodeFrame` skips the derived `Debug` so that node keys
//! and stream bytes never reach logs; `croffle_proto` implements a redacting
//! one instead.

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let protoc = protoc_bin_vendored::protoc_bin_path()?;
    prost_build::Config::new()
        .protoc_executable(protoc)
        .skip_debug([".croffle.v1.NodeFrame"])
        .compile_protos(
            &["croffle/v1/envelope.proto", "croffle/v1/node.proto"],
            &["."],
        )?;
    Ok(())
}
