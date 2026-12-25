//! Generates the gRPC service from the method list below, which matches `echo.proto`. This avoids
//! a build that needs the protobuf compiler.

use tonic_build::manual::{Builder, Method, Service};

fn main() {
    let method = |name: &str, route: &str| {
        Method::builder()
            .name(name)
            .route_name(route)
            .input_type("crate::grpc::Message")
            .output_type("crate::grpc::Message")
            .codec_path("tonic_prost::ProstCodec")
    };
    let service = Service::builder()
        .name("Echo")
        .package("rawbyte.lab")
        .method(method("unary", "Unary").build())
        .method(
            method("server_stream", "ServerStream")
                .server_streaming()
                .build(),
        )
        .method(
            method("client_stream", "ClientStream")
                .client_streaming()
                .build(),
        )
        .method(
            method("both_streams", "BothStreams")
                .client_streaming()
                .server_streaming()
                .build(),
        )
        .method(method("denied", "Denied").build())
        .build();
    Builder::new().build_client(false).compile(&[service]);
    println!("cargo::rerun-if-changed=build.rs");
}
