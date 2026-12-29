//! Answers that stay the same for as long as this build runs: the tables made
//! from the game files. A page gets one packed with gzip, which takes a
//! megabyte down to a fraction, and with a mark. The next time it sends the
//! mark back and gets only the word that nothing changed.
use axum::{
    body::Bytes,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::io::Write;

pub struct Fixed {
    plain: Bytes,
    /// None when packing gained nothing.
    packed: Option<Bytes>,
    mark: HeaderValue,
}
impl Fixed {
    pub fn new(text: impl Into<Vec<u8>>) -> Self {
        let plain: Vec<u8> = text.into();
        let sum = ring::digest::digest(&ring::digest::SHA256, &plain);
        let mark: String = sum.as_ref()[..12].iter().map(|b| format!("{b:02x}")).collect();
        let mut pack = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
        let packed = pack.write_all(&plain).and_then(|()| pack.finish()).ok().filter(|p| p.len() < plain.len());
        Self {
            plain: plain.into(),
            packed: packed.map(Into::into),
            mark: HeaderValue::from_str(&format!("\"{mark}\"")).expect("hex in quotes"),
        }
    }
    pub fn of(value: &serde_json::Value) -> Self {
        Self::new(serde_json::to_vec(value).unwrap_or_default())
    }
    #[cfg(test)]
    pub fn text(&self) -> &[u8] {
        &self.plain
    }
    /// The browser keeps its copy, and asks each time whether it still holds.
    pub fn answer(&self, asked: &HeaderMap) -> Response {
        let same = [
            (header::ETAG, self.mark.clone()),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
            (header::VARY, HeaderValue::from_static("Accept-Encoding")),
        ];
        let seen = asked.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok());
        if seen.is_some_and(|list| list.split(',').any(|m| m.trim().trim_start_matches("W/") == self.mark)) {
            return (StatusCode::NOT_MODIFIED, same).into_response();
        }
        let json = (header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let takes = asked.get_all(header::ACCEPT_ENCODING).iter().filter_map(|v| v.to_str().ok());
        let gzip = takes.flat_map(|line| line.split(',')).any(|way| {
            let mut parts = way.split(';').map(str::trim);
            let named = parts.next().is_some_and(|name| name.eq_ignore_ascii_case("gzip"));
            // "gzip;q=0" says no.
            named && !parts.any(|p| matches!(p.strip_prefix("q=").map(str::parse::<f32>), Some(Ok(q)) if q == 0.))
        });
        match self.packed.as_ref().filter(|_| gzip) {
            Some(packed) => {
                let how = (header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
                (same, [json, how], packed.clone()).into_response()
            }
            None => (same, [json], self.plain.clone()).into_response(),
        }
    }
}

/// A short mark of a view that changes when the view does. A page sends back
/// the mark it has, and gets the view again only when it is another one. The
/// view goes into the sum as it is written, without its whole text in between.
pub fn mark(view: &serde_json::Value) -> String {
    struct Sum(std::hash::DefaultHasher);
    impl Write for Sum {
        fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
            std::hash::Hasher::write(&mut self.0, text);
            Ok(text.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut sum = Sum(std::hash::DefaultHasher::new());
    // Writing into a sum cannot fail.
    let _ = serde_json::to_writer(&mut sum, view);
    format!("{:x}", std::hash::Hasher::finish(&sum.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    fn ask(pairs: &[(header::HeaderName, &str)]) -> HeaderMap {
        pairs.iter().map(|(k, v)| (k.clone(), HeaderValue::from_str(v).unwrap())).collect()
    }
    #[test]
    fn a_mark_follows_the_view() {
        let one = serde_json::json!({"rows":[1,2,{"name":"Polar","size":"S1"}]});
        let mut other = one.clone();
        assert_eq!(mark(&one), mark(&other));
        other["rows"][2]["size"] = "S2".into();
        assert_ne!(mark(&one), mark(&other));
    }
    #[tokio::test]
    async fn packed_once_and_not_sent_twice() {
        let text = format!("{{\"rows\":[{}0]}}", "12345,".repeat(4000));
        let table = Fixed::new(text.clone());
        let body = async |r: Response| axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        // A browser that takes gzip gets the small one, and the same text out of it.
        let first = table.answer(&ask(&[(header::ACCEPT_ENCODING, "gzip, deflate, br")]));
        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(first.headers()[header::CONTENT_ENCODING], "gzip");
        assert_eq!(first.headers()[header::CACHE_CONTROL], "no-cache");
        assert_eq!(first.headers()[header::CONTENT_TYPE], "application/json");
        let mark = first.headers()[header::ETAG].to_str().unwrap().to_owned();
        let packed = body(first).await;
        assert!(packed.len() * 10 < text.len(), "{}", packed.len());
        let mut back = String::new();
        flate2::read::GzDecoder::new(&packed[..]).read_to_string(&mut back).unwrap();
        assert_eq!(back, text);
        // One that does not, or says so with q=0, gets it as it is.
        for takes in [None, Some("identity"), Some("gzip;q=0, identity"), Some("br")] {
            let plain = table.answer(&takes.map_or_else(HeaderMap::new, |t| ask(&[(header::ACCEPT_ENCODING, t)])));
            assert!(plain.headers().get(header::CONTENT_ENCODING).is_none(), "{takes:?}");
            assert_eq!(body(plain).await, text.as_bytes());
        }
        // The mark back means nothing is sent, also in a list and as a weak one.
        for seen in [mark.clone(), format!("\"other\", {mark}"), format!("W/{mark}")] {
            let again = table.answer(&ask(&[(header::IF_NONE_MATCH, &seen), (header::ACCEPT_ENCODING, "gzip")]));
            assert_eq!(again.status(), StatusCode::NOT_MODIFIED, "{seen}");
            assert_eq!(again.headers()[header::ETAG].to_str().unwrap(), mark);
            assert!(body(again).await.is_empty());
        }
        // Another table, another mark.
        let other = Fixed::new("{}").answer(&ask(&[(header::IF_NONE_MATCH, &mark)]));
        assert_eq!(other.status(), StatusCode::OK);
        assert!(other.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(body(other).await, "{}".as_bytes());
    }
}
