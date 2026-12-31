//! Generates the Rust types for the protobuf schema with prost.
//!
//! Uses the protoc binary vendored by `protoc-bin-vendored`, so no system
//! protoc is needed. Secret-bearing messages skip derived `Debug`;
//! `croffle_proto` supplies redacting implementations instead.

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let protoc = protoc_bin_vendored::protoc_bin_path()?;
    prost_build::Config::new()
        .protoc_executable(protoc)
        .skip_debug([
            ".croffle.v1.NodeFrame",
            ".croffle.v1.Authenticate",
            ".croffle.v1.RpcFrame",
            ".croffle.v1.RpcUpload",
            ".croffle.v1.RpcChunk",
            ".croffle.v1.RpcData",
            ".croffle.v1.RpcInvoke",
            ".croffle.v1.RpcReply",
            ".croffle.v1.RpcValue",
            ".croffle.v1.RpcField",
            ".croffle.v1.RpcMediaOpen",
        ])
        // Few events have one.
        .boxed(".croffle.v1.Event.post")
        .compile_protos(
            &[
                "croffle/v1/envelope.proto",
                "croffle/v1/node.proto",
                "croffle/v1/rpc.proto",
            ],
            &["."],
        )?;
    Ok(())
}
