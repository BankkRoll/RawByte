//! Every field with its type, areas and description.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

/// A part of the product that accepts queries. The command line and MCP use the area of the
/// command they call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    /// Traffic history and stream messages.
    Traffic,
    /// The application map.
    Map,
    /// Findings and evidence.
    Findings,
    /// Matchers of traffic rules, which test one live message at a time.
    Rules,
    /// Scanner policies and results.
    Scanner,
    /// The coverage board.
    Coverage,
}

impl Area {
    /// Every area.
    pub const ALL: &[Self] = &[
        Self::Traffic,
        Self::Map,
        Self::Findings,
        Self::Rules,
        Self::Scanner,
        Self::Coverage,
    ];

    /// Name shown to people.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Traffic => "Traffic",
            Self::Map => "Map",
            Self::Findings => "Findings",
            Self::Rules => "Rules",
            Self::Scanner => "Scanner",
            Self::Coverage => "Coverage",
        }
    }
}

/// What a field holds, which decides the allowed operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum ValueType {
    /// Free text.
    Text,
    /// A host name or address.
    Host,
    /// A name with a value, such as a header. The detail is the separator between them.
    Pair(char),
    /// A content type.
    Media,
    /// One of a fixed set of words.
    Keyword(&'static [&'static str]),
    /// A whole number between two bounds, both included.
    Number(u64, u64),
    /// A size in bytes.
    Size,
    /// A length of time in milliseconds.
    Duration,
    /// A moment.
    Time,
    /// An IP address.
    Address,
    /// Present or absent, without a value.
    Flag,
}

impl ValueType {
    /// Whether `~`, regular expressions and `cs:` apply.
    pub const fn is_text(self) -> bool {
        matches!(self, Self::Text | Self::Host | Self::Pair(_) | Self::Media)
    }

    /// Whether ranges and `<`, `<=`, `>`, `>=` apply.
    pub const fn is_ordered(self) -> bool {
        matches!(
            self,
            Self::Number(..) | Self::Size | Self::Duration | Self::Time
        )
    }

    /// Whether values of both types can be compared with each other.
    pub fn is_comparable_with(self, other: Self) -> bool {
        self.is_ordered() && std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// The forms this type accepts after a field name, for help and error messages.
    pub const fn operators(self) -> &'static [&'static str] {
        match self {
            Self::Text | Self::Host | Self::Pair(_) | Self::Media => {
                &[":value", "~value", "=/pattern/", ":(a,b)"]
            }
            Self::Keyword(_) | Self::Address => &[":value", ":(a,b)"],
            Self::Number(..) | Self::Size | Self::Duration | Self::Time => {
                &[":value", ":from..to", ":(a,b)", ">", ">=", "<", "<="]
            }
            Self::Flag => &[],
        }
    }
}

/// Everything known about a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct FieldInfo {
    /// Name used in queries.
    pub name: &'static str,
    /// What the field holds.
    pub value_type: ValueType,
    /// Whether one record can hold several values.
    pub is_list: bool,
    /// Whether `sort` accepts the field.
    pub is_sortable: bool,
    /// Where the field can be used.
    pub areas: &'static [Area],
    /// One line for help and autocomplete.
    pub description: &'static str,
    /// Common values for autocomplete. Other values are accepted unless the type is a keyword.
    pub examples: &'static [&'static str],
}

const EVERYWHERE: &[Area] = Area::ALL;
const MESSAGE: &[Area] = &[Area::Traffic, Area::Rules, Area::Scanner];
const MESSAGE_AND_MAP: &[Area] = &[Area::Traffic, Area::Map, Area::Rules, Area::Scanner];
const CLIENT: &[Area] = &[Area::Traffic, Area::Rules];
const REVIEWED: &[Area] = &[
    Area::Traffic,
    Area::Map,
    Area::Findings,
    Area::Scanner,
    Area::Coverage,
];
const WORK: &[Area] = &[Area::Traffic, Area::Findings, Area::Scanner, Area::Coverage];
const TRAFFIC_AND_MAP: &[Area] = &[Area::Traffic, Area::Map];
const TRAFFIC: &[Area] = &[Area::Traffic];

const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const MEDIA: &[&str] = &[
    "json",
    "html",
    "javascript",
    "css",
    "image",
    "font",
    "xml",
    "text",
    "multipart/form-data",
    "application/x-www-form-urlencoded",
];

/// Columns: variant, name, type, shape, areas, examples, description. The shape is `sort` for a
/// single value that can be sorted, `one` for a single value that cannot, `many` for a list.
macro_rules! fields {
    ($($variant:ident $name:literal $kind:expr, $shape:ident, $areas:expr, $examples:expr, $text:literal;)*) => {
        /// A field of the query language.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Field {
            $(#[doc = $text] $variant,)*
        }

        impl Field {
            /// Every field, in the order help shows them.
            pub const ALL: &[Self] = &[$(Self::$variant,)*];

            /// Everything known about the field.
            pub const fn info(self) -> FieldInfo {
                match self {
                    $(Self::$variant => FieldInfo {
                        name: $name,
                        value_type: $kind,
                        is_list: fields!(@list $shape),
                        is_sortable: fields!(@sort $shape),
                        areas: $areas,
                        description: $text,
                        examples: $examples,
                    },)*
                }
            }
        }
    };
    (@list many) => { true };
    (@list $other:ident) => { false };
    (@sort sort) => { true };
    (@sort $other:ident) => { false };
}

use ValueType::{Address, Duration, Flag, Host, Keyword, Media, Number, Pair, Size, Text, Time};

fields! {
    Method "method" Text, sort, EVERYWHERE, METHODS, "Request method";
    Scheme "scheme" Keyword(&["http", "https", "ws", "wss"]), sort, EVERYWHERE, &[], "URL scheme";
    Host "host" Host, sort, EVERYWHERE, &[], "Host name or address, without the port";
    Port "port" Number(0, 65_535), sort, EVERYWHERE, &["80", "443", "8080"], "Port of the target";
    Path "path" Text, sort, EVERYWHERE, &[], "URL path, without the query string";
    Query "query" Text, one, MESSAGE, &[], "Raw query string, without the question mark";
    Param "param" Pair('='), many, EVERYWHERE, &[], "Query, form or path parameter, by name or as name=value";
    Header "header" Pair(':'), many, MESSAGE, &[], "Header of the request or response, by name or as \"name: value\"";
    Cookie "cookie" Pair('='), many, MESSAGE, &[], "Cookie sent or set, by name or as name=value";
    Body "body" Text, many, MESSAGE, &[], "Body of the request or response";
    Type "type" Media, many, MESSAGE_AND_MAP, MEDIA, "Content type of the request or response";
    RequestHeader "request.header" Pair(':'), many, MESSAGE, &[], "Request header, by name or as \"name: value\"";
    RequestBody "request.body" Text, one, MESSAGE, &[], "Request body";
    RequestType "request.type" Media, sort, MESSAGE_AND_MAP, MEDIA, "Content type of the request";
    RequestSize "request.size" Size, sort, MESSAGE, &[], "Size of the request body";
    Status "status" Number(0, 999), sort, MESSAGE_AND_MAP, &["200", "2xx", "3xx", "401", "403", "404", "4xx", "5xx"], "Response status";
    ResponseHeader "response.header" Pair(':'), many, MESSAGE, &[], "Response header, by name or as \"name: value\"";
    ResponseBody "response.body" Text, one, MESSAGE, &[], "Response body";
    ResponseType "response.type" Media, sort, MESSAGE_AND_MAP, MEDIA, "Content type of the response";
    ResponseSize "response.size" Size, sort, MESSAGE, &[], "Size of the response body";
    Title "title" Text, sort, MESSAGE_AND_MAP, &[], "Title of an HTML response";
    Redirect "redirect" Text, sort, MESSAGE, &[], "Where the response redirects to";
    Size "size" Size, sort, MESSAGE, &["10kb..", "1mb.."], "Size of the response body, or of one stream message";
    Time "time" Time, sort, EVERYWHERE, &[], "When the record was made";
    Duration "duration" Duration, sort, MESSAGE, &["1s..", "5s.."], "Time from sending the request to the end of the response";
    Count "count" Number(0, crate::limits::MAX_NUMBER), sort, TRAFFIC_AND_MAP, &[], "How many near-identical requests the row stands for";
    Protocol "protocol" Text, sort, MESSAGE_AND_MAP, &["http/1.1", "http/2", "http/3", "websocket", "sse", "grpc"], "Protocol of the connection";
    Tls "tls" Text, sort, MESSAGE_AND_MAP, &["1.2", "1.3"], "TLS version. Missing on a plain connection";
    Ip "ip" Address, sort, MESSAGE_AND_MAP, &[], "Address of the target, or a network such as 10.0.0.0/8";
    Process "process" Text, sort, CLIENT, &[], "Program that sent the request";
    Device "device" Text, sort, CLIENT, &[], "Device that sent the request";
    Source "source" Text, sort, WORK, &["browser", "user", "script", "pack", "agent", "mcp"], "Who caused the record";
    Identity "identity" Text, sort, EVERYWHERE, &[], "Identity that was used";
    Role "role" Text, sort, EVERYWHERE, &[], "Role of the identity";
    Tenant "tenant" Text, sort, EVERYWHERE, &[], "Tenant of the identity";
    Scope "scope" Keyword(&["in", "out"]), sort, EVERYWHERE, &[], "Whether the target is in scope";
    Rule "rule" Text, many, TRAFFIC, &[], "Traffic rule that changed the exchange";
    Run "run" Text, sort, WORK, &[], "Run that produced the record";
    Check "check" Text, many, WORK, &[], "Pack check, such as WEB-C01";
    Tag "tag" Text, many, REVIEWED, &[], "Tag";
    Color "color" Text, sort, TRAFFIC_AND_MAP, &[], "Color mark";
    Comment "comment" Text, many, REVIEWED, &[], "Comment";
    Collection "collection" Text, many, TRAFFIC, &[], "Collection that holds the record";
    Finding "finding" Keyword(&["lead", "reproduced", "challenged", "confirmed", "reported"]), many, REVIEWED, &[], "State of a linked finding";
    Coverage "coverage" Keyword(&["not-started", "not-applicable", "blocked", "tested", "finding"]), many, REVIEWED, &[], "Coverage state";
    GraphqlOperation "graphql.operation" Text, many, MESSAGE_AND_MAP, &[], "GraphQL operation name";
    GrpcMethod "grpc.method" Text, sort, MESSAGE_AND_MAP, &[], "gRPC method, as package.Service/Method";
    WsDirection "ws.direction" Keyword(&["sent", "received"]), sort, MESSAGE, &[], "Direction of a WebSocket message, seen from the client";
    Event "event" Text, sort, MESSAGE, &[], "Name of a server-sent event";
    Auth "auth" Flag, one, MESSAGE_AND_MAP, &[], "Whether the request carries credentials. Use has:auth";
}

impl Field {
    /// Finds a field by name, ignoring case.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|field| field.name().eq_ignore_ascii_case(name))
    }

    /// Name used in queries.
    pub const fn name(self) -> &'static str {
        self.info().name
    }

    /// What the field holds.
    pub const fn value_type(self) -> ValueType {
        self.info().value_type
    }

    /// Whether the field can be used in an area.
    pub fn is_in(self, area: Area) -> bool {
        self.info().areas.contains(&area)
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Serialize for Field {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Field {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name).ok_or_else(|| D::Error::custom("unknown field"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{Field, ValueType};

    #[test]
    fn names_are_unique_and_found_in_any_case() {
        let names: HashSet<_> = Field::ALL.iter().map(|field| field.name()).collect();
        assert_eq!(names.len(), Field::ALL.len());
        for field in Field::ALL {
            assert_eq!(Field::from_name(&field.name().to_uppercase()), Some(*field));
            assert!(!field.info().areas.is_empty(), "{field}");
            let json = serde_json::to_string(field).unwrap();
            assert_eq!(serde_json::from_str::<Field>(&json).unwrap(), *field);
        }
    }

    #[test]
    fn only_single_values_are_sortable() {
        for field in Field::ALL {
            let info = field.info();
            assert!(!(info.is_list && info.is_sortable), "{field}");
            if info.value_type == ValueType::Flag {
                assert!(!info.is_sortable);
            }
        }
    }
}
