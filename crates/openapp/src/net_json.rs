//! JSON body helpers for [`net`](crate::net) — the sealed [`RequestJsonExt`] /
//! [`ResponseJsonExt`] serde ext-traits and their [`JsonError`].
//!
//! # Why these live here and not in `openapp-net`
//!
//! [`openapp-net`](crate::net) is deliberately byte-oriented: a [`Request`]
//! carries a `Vec<u8>` body, a [`Response`] hands back `&[u8]`, and NO foreign
//! type (serde, `serde_json`) appears in any of its signatures. That bounded
//! core is the stable surface. The serde contract — serialize a value into the
//! body, stamp `content-type: application/json`, and deserialize a reply — is an
//! OPTIONAL capability assembled ONE TIER UP, in the umbrella, behind the
//! `net-json` feature. This mirrors the `net-ureq` precedent, where the bundled
//! reference client is likewise a feature that bolts capability onto the core
//! without widening its signatures.
//!
//! # Why `Result`, when the `net` builders are an infallible chain
//!
//! [`Request::post`](crate::net::Request::post)`.header(..).body(..)` never
//! fails — every knob is total. Serialization, by contrast, CAN fail (a map with
//! non-string keys, a `Serialize` impl that errors), and that failure is a
//! call-site programming error, not a transport condition. So [`json`] returns a
//! [`Result`] surfaced right at the `?`, rather than deferring a silent bad body
//! to the wire. The module never logs or traces — a [`JsonError`] is app-facing
//! only.
//!
//! [`json`]: RequestJsonExt::json
//!
//! # Example
//!
//! ```
//! use openapp::net::{Request, Response};
//! use openapp::net::{RequestJsonExt, ResponseJsonExt};
//!
//! # fn demo() -> Result<(), openapp::net::JsonError> {
//! // Serialize a value into the body + stamp the content-type header.
//! let req = Request::post("https://api.example.invalid/echo").json(&vec![1_u32, 2, 3])?;
//! assert_eq!(req.body_bytes(), b"[1,2,3]");
//! assert_eq!(req.headers().iter().any(|(k, v)| k == "content-type" && v == "application/json"), true);
//!
//! // Deserialize a reply body back into a typed value.
//! let resp = Response::new(200, Vec::new(), b"[1,2,3]".to_vec());
//! let nums: Vec<u32> = resp.json()?;
//! assert_eq!(nums, vec![1, 2, 3]);
//! # Ok(())
//! # }
//! # demo().unwrap();
//! ```

use crate::net::{Request, Response};

/// Private supertrait: the sealing mechanism. Only [`Request`] and [`Response`]
/// implement it, so [`RequestJsonExt`] / [`ResponseJsonExt`] cannot be
/// implemented for any downstream type — the public-API-hardening bar. Not
/// nameable outside this module, so the seal cannot be forged.
mod sealed {
    pub trait Sealed {}
    impl Sealed for super::Request {}
    impl Sealed for super::Response {}
}

/// Which direction of a JSON conversion failed, recorded so [`JsonError`]'s
/// `Display` can name it.
#[derive(Debug, Clone, Copy)]
enum Side {
    Serialize,
    Deserialize,
}

impl Side {
    fn as_str(self) -> &'static str {
        match self {
            Side::Serialize => "serialize",
            Side::Deserialize => "deserialize",
        }
    }
}

/// A JSON conversion failure — either a request body that could not be
/// serialized or a response body that could not be deserialized.
///
/// The underlying codec cause is type-erased: no `serde_json` type is a field
/// of this error, so a codec bump changes neither its public surface nor its
/// auto traits (policy P5: an error embeds no foreign type). Read the cause
/// through the standard [`std::error::Error::source`] chain; the [`Display`]
/// names which side failed and includes the codec's own message.
///
/// [`Display`]: std::fmt::Display
#[derive(Debug)]
pub struct JsonError {
    side: Side,
    // Type-erased: the foreign type is neither public nor a field (P5).
    source: Box<dyn std::error::Error + Send + Sync>,
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "failed to {} JSON: {}", self.side.as_str(), self.source)
    }
}

impl std::error::Error for JsonError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.source)
    }
}

/// Serialize a value into a [`Request`] body as JSON.
///
/// Sealed: implemented only for [`Request`] (the private `sealed::Sealed`
/// supertrait bars downstream impls).
///
/// # Example
///
/// ```
/// use openapp::net::Request;
/// use openapp::net::RequestJsonExt;
///
/// # fn demo() -> Result<(), openapp::net::JsonError> {
/// let req = Request::post("https://api.example.invalid/x").json(&vec![1_u32, 2, 3])?;
/// assert_eq!(req.body_bytes(), b"[1,2,3]");
/// assert!(req
///     .headers()
///     .iter()
///     .any(|(k, v)| k == "content-type" && v == "application/json"));
/// # Ok(())
/// # }
/// # demo().unwrap();
/// ```
pub trait RequestJsonExt: sealed::Sealed + Sized {
    /// Serialize `value` to JSON, set it as the request body, and add a
    /// `content-type: application/json` header. Returns [`JsonError`] if
    /// serialization fails (a call-site programming error, surfaced here rather
    /// than sent as a malformed body).
    ///
    /// The header is APPENDED — [`Request::header`] keeps duplicates by design
    /// (the transport decides how repeats serialize). So let `json` own the
    /// content-type: do not set one yourself before (or after) calling it, or
    /// the request will carry two. `content-type` is not a credential, so the
    /// request still follows redirects as a header-free one would; a
    /// credential header added with [`Request::header`] stops that (the
    /// transport's redirect guard).
    fn json<T: serde::Serialize + ?Sized>(self, value: &T) -> Result<Request, JsonError>;
}

impl RequestJsonExt for Request {
    fn json<T: serde::Serialize + ?Sized>(self, value: &T) -> Result<Request, JsonError> {
        let bytes = serde_json::to_vec(value).map_err(|source| JsonError {
            side: Side::Serialize,
            source: Box::new(source),
        })?;
        Ok(self.body(bytes).header("content-type", "application/json"))
    }
}

/// Deserialize a [`Response`] body from JSON into a typed value.
///
/// Sealed: implemented only for [`Response`] (the private `sealed::Sealed`
/// supertrait bars downstream impls).
///
/// # Example
///
/// ```
/// use openapp::net::Response;
/// use openapp::net::ResponseJsonExt;
///
/// # fn demo() -> Result<(), openapp::net::JsonError> {
/// let resp = Response::new(200, Vec::new(), br#"{"ok":true}"#.to_vec());
/// let map: std::collections::BTreeMap<String, bool> = resp.json()?;
/// assert_eq!(map["ok"], true);
/// # Ok(())
/// # }
/// # demo().unwrap();
/// ```
pub trait ResponseJsonExt: sealed::Sealed {
    /// Deserialize the response body bytes as JSON into `T`. Returns
    /// [`JsonError`] if the body is not valid JSON for `T`; the typed value is
    /// never produced on failure.
    fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, JsonError>;
}

impl ResponseJsonExt for Response {
    fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, JsonError> {
        serde_json::from_slice(self.body()).map_err(|source| JsonError {
            side: Side::Deserialize,
            source: Box::new(source),
        })
    }
}
