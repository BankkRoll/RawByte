//! Sends requests exactly as written, and only when every reading of them is in scope.
//!
//! Every Rawbyte tool sends through [`Client`]. The gate decides where connections may go, but
//! with TLS it sees only encrypted bytes. This crate is what keeps the requests inside them in
//! scope, so it is held to the same standard as the gate:
//!
//! - It has no socket of its own. Every connection comes from [`rawbyte_gate::Gate::connect`].
//! - It announces what the final bytes say, never what a caller claims. A message that servers
//!   could read in several ways is allowed only if all of them are in scope.
//! - It writes exactly the bytes of the message. The one exception are headers that the program
//!   requires, and [`Decision::added_headers`] names them.
//!
//! Modules:
//!
//! - `reading`: every host, path and request that a server could find in a message
//! - `announce`: checks and counts them with the gate, and hands out the only form that is sent
//! - `connection`: opening and reusing connections
//! - `exchange`: moving bytes, time limits, and how much was sent
//! - `upload`: a request body that is sent while it arrives
//! - `http1`, `http2`: parsers for hostile servers
//! - `tls`: certificates and handshakes
//! - `certificate`: what a certificate says about itself
//! - `redirect`, `alternative`: following a server's pointers, each time as a new request
//! - `decode`: unpacking compressed bodies within limits
//! - `grpc`: the messages of gRPC calls, and what is inside them
//!
//! HTTP/3 is missing, because it needs UDP and the gate opens only TCP connections.

mod alternative;
mod announce;
mod certificate;
mod client;
mod connection;
mod decode;
mod error;
mod exchange;
mod grpc;
mod http1;
mod http1_exchange;
mod http2;
mod message;
mod reading;
mod redirect;
mod response;
mod tls;
mod upload;

pub use alternative::{Alternative, AlternativeError};
pub use announce::{Guard, MessagePreview, NamedHost};
pub use certificate::CertificateFacts;
pub use client::{
    Announced, Client, Decision, Exchange, Failed, Options, Request, Retry, Sender, ServerName,
};
pub use connection::ConnectionDetails;
pub use decode::{DecodeEnd, DecodeError, Decoded, decode};
pub use error::{ClientError, Http2Error, ResponseLimit, Step};
pub use exchange::{Memory, Sent, Sink, Timeouts, Timings};
pub use grpc::{
    GrpcBody, GrpcEnd, GrpcForm, GrpcMessage, ProtobufError, ProtobufField, ProtobufValue,
    decode_grpc, read_protobuf,
};
pub use http1::ResponseLimits;
pub use http2::Http2Settings;
pub use message::{Field, Http2Request, Message, Payload};
pub use reading::{Place, Unclear, changes_receiver, upload_length};
pub use redirect::{FollowEnd, Followed, NotFollowed, next_request};
pub use response::{End, Oddity, Response};
pub use tls::{
    CertificateProblem, CertificateReport, ClientAuthentication, ClientCertificate,
    HandshakeFailed, HandshakeProblem, HostTls, Relaxation, Relaxed, Secured, TlsDetails, TlsError,
    TlsSettings, TlsVersion, Trust,
};
pub use upload::{Upload, UploadPlace, UploadSource, upload};
