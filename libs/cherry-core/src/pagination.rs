// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Cursor pagination: the validated request ([`Pagination`]), its result
//! ([`Page`]), and the opaque [`Cursor`] carrying an endpoint-defined keyset.
//!
//! A cursor is an opaque, versioned token: the unpadded base64url of a small
//! JSON envelope holding a version, a kind tag, and the endpoint's payload. The
//! kind tag binds a cursor to the listing (and, later, the sort) that minted it,
//! so a cursor cannot be replayed against a different one. Each listing picks
//! its own [`Keyset`] payload; every list today seeks on its `id`
//! (`ORDER BY id DESC`, `WHERE id < $cursor`), but a payload may carry whatever
//! sort/filter columns a future listing needs. Repositories over-fetch one row
//! to detect a next page and mint the last retained row's cursor as
//! [`Page::next_cursor`]. A limit outside `1..=MAX_LIMIT` is rejected, so no
//! caller can request an unbounded list.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, de};

use crate::error::Error;

/// The page size used when a request omits `limit`.
pub const DEFAULT_LIMIT: u8 = 25;

/// The largest page size a request may ask for.
pub const MAX_LIMIT: u8 = 100;

// The over-fetch probe is `limit + 1`, so the cap must leave headroom.
const _: () = assert!(MAX_LIMIT < u8::MAX);

/// The cursor envelope version; bump it when the envelope shape changes.
const CURSOR_VERSION: u8 = 1;

/// A requested page size outside `1..=MAX_LIMIT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("limit must be between 1 and {MAX_LIMIT}")]
pub struct InvalidLimit;

/// An endpoint's keyset position: the sort/filter columns a cursor carries.
///
/// The kind tag binds the payload to the listing (and sort) that minted it, so
/// a cursor minted for one list is rejected on another. Implementors are
/// typically a listing's id newtype; a listing that sorts on more than its id
/// defines a small `Serialize + DeserializeOwned` struct instead.
pub trait Keyset: Serialize + DeserializeOwned {
    /// The stable tag identifying the listing (and sort) this key belongs to.
    const KIND: &'static str;
}

/// A keyset-paginated request: at most `limit` rows strictly after `after`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pagination<K> {
    limit: u8,
    after: Option<K>,
}

impl<K> Pagination<K> {
    /// The first page: [`DEFAULT_LIMIT`] rows and no cursor.
    pub fn first() -> Self {
        Self {
            limit: DEFAULT_LIMIT,
            after: None,
        }
    }

    /// Build a request, rejecting a limit outside `1..=MAX_LIMIT`.
    pub fn new(limit: u8, after: Option<K>) -> Result<Self, InvalidLimit> {
        if (1..=MAX_LIMIT).contains(&limit) {
            Ok(Self { limit, after })
        } else {
            Err(InvalidLimit)
        }
    }

    /// The maximum number of rows to return.
    pub fn limit(&self) -> u8 {
        self.limit
    }

    /// The number of rows a repository must fetch to detect a next page.
    pub fn fetch_limit(&self) -> u64 {
        u64::from(self.limit) + 1
    }

    /// The decoded keyset position to page after, if any.
    pub fn after(&self) -> Option<&K> {
        self.after.as_ref()
    }
}

impl<K> Default for Pagination<K> {
    fn default() -> Self {
        Self::first()
    }
}

/// The `limit`/`after` wire shape, before the limit and cursor are validated.
#[derive(Deserialize)]
struct RawPagination {
    limit: Option<u8>,
    after: Option<String>,
}

impl<'de, K: Keyset> Deserialize<'de> for Pagination<K> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawPagination::deserialize(deserializer)?;

        let after = raw
            .after
            .map(|token| Cursor::decode_token::<K>(&token))
            .transpose()
            .map_err(de::Error::custom)?;

        Pagination::new(raw.limit.unwrap_or(DEFAULT_LIMIT), after).map_err(de::Error::custom)
    }
}

/// An opaque keyset token: a versioned, kind-tagged envelope around an
/// endpoint's [`Keyset`] payload.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(value_type = String))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "An opaque cursor into the list; pass it back unchanged as `after` to fetch the next page."
    )
)]
pub struct Cursor(String);

/// The JSON envelope a cursor token encodes.
#[derive(Serialize, Deserialize)]
struct Envelope {
    v: u8,
    k: String,
    p: serde_json::Value,
}

impl Cursor {
    /// Mint a cursor for `K`'s listing from a keyset position.
    pub fn encode<K: Keyset>(position: &K) -> Result<Self, CursorError> {
        let payload = serde_json::to_value(position).map_err(CursorError::Encode)?;

        let envelope = Envelope {
            v: CURSOR_VERSION,
            k: K::KIND.to_string(),
            p: payload,
        };

        let json = serde_json::to_vec(&envelope).map_err(CursorError::Encode)?;

        Ok(Self(URL_SAFE_NO_PAD.encode(json)))
    }

    /// Decode this cursor into `K`, checking it was minted for `K`'s listing.
    pub fn decode<K: Keyset>(&self) -> Result<K, CursorError> {
        Self::decode_token::<K>(&self.0)
    }

    /// Decode a raw token into `K`, checking its version and kind tag.
    fn decode_token<K: Keyset>(token: &str) -> Result<K, CursorError> {
        let bytes = URL_SAFE_NO_PAD
            .decode(token)
            .map_err(|_| CursorError::Malformed)?;

        let envelope: Envelope =
            serde_json::from_slice(&bytes).map_err(|_| CursorError::Malformed)?;

        if envelope.v != CURSOR_VERSION {
            return Err(CursorError::UnsupportedVersion);
        }

        if envelope.k != K::KIND {
            return Err(CursorError::KindMismatch);
        }

        serde_json::from_value(envelope.p).map_err(|_| CursorError::Malformed)
    }
}

impl std::fmt::Display for Cursor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A cursor could not be encoded or decoded.
#[derive(Debug, Error)]
pub enum CursorError {
    /// The token is not a base64url JSON envelope, or its payload is invalid.
    #[error("the cursor is malformed")]
    Malformed,

    /// The token's envelope version is not supported.
    #[error("the cursor version is not supported")]
    UnsupportedVersion,

    /// The token was minted for a different listing or sort.
    #[error("the cursor was issued for a different listing")]
    KindMismatch,

    /// A fresh keyset position could not be encoded (an internal defect).
    #[error("the cursor could not be encoded")]
    Encode(#[source] serde_json::Error),
}

/// A keyset page: its rows and the cursor for the next page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    items: Vec<T>,
    next_cursor: Option<Cursor>,
}

impl<T> Page<T> {
    /// An empty page with no next cursor.
    pub fn empty() -> Self {
        Self {
            items: Vec::new(),
            next_cursor: None,
        }
    }

    /// Build a page from a `limit + 1` over-fetch.
    ///
    /// When more than `limit` rows are present, the extra row is dropped and
    /// the last retained row's cursor (via `cursor_of`) becomes the page's
    /// `next_cursor`.
    pub fn from_overfetch(
        mut items: Vec<T>,
        limit: u8,
        cursor_of: impl FnOnce(&T) -> Result<Cursor, CursorError>,
    ) -> Result<Self, CursorError> {
        let limit = usize::from(limit);

        let next_cursor = if items.len() > limit {
            items.truncate(limit);
            items.last().map(cursor_of).transpose()?
        } else {
            None
        };

        Ok(Self { items, next_cursor })
    }

    /// The page's rows.
    pub fn items(&self) -> &[T] {
        &self.items
    }

    /// Consume the page, yielding its rows.
    pub fn into_items(self) -> Vec<T> {
        self.items
    }

    /// Consume the page, yielding its rows and the next-page cursor.
    pub fn into_parts(self) -> (Vec<T>, Option<Cursor>) {
        (self.items, self.next_cursor)
    }

    /// The cursor to pass as `after` for the next page, if any.
    pub fn next_cursor(&self) -> Option<Cursor> {
        self.next_cursor.clone()
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    struct IdKeyset {
        id: u128,
    }

    impl Keyset for IdKeyset {
        const KIND: &'static str = "test.by_id";
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    struct OtherKeyset {
        id: u128,
    }

    impl Keyset for OtherKeyset {
        const KIND: &'static str = "other.by_id";
    }

    fn cursor_of(_item: &u8) -> Result<Cursor, CursorError> {
        Cursor::encode(&IdKeyset { id: 2 })
    }

    #[test]
    fn default_is_the_first_page() {
        let page = Pagination::<IdKeyset>::default();
        assert_eq!(page.limit(), DEFAULT_LIMIT);
        assert!(page.after().is_none());
        assert_eq!(page.fetch_limit(), u64::from(DEFAULT_LIMIT) + 1);
    }

    #[test]
    fn consuming_a_page_yields_its_rows() {
        let page = Page::from_overfetch(vec![1, 2], 5, cursor_of).unwrap();

        assert_eq!(page.items(), &[1, 2]);
        assert_eq!(page.into_items(), vec![1, 2]);
    }

    #[test]
    fn empty_page_has_no_rows_or_cursor() {
        let page = Page::<u8>::empty();

        assert!(page.items().is_empty());
        assert!(page.next_cursor().is_none());
    }

    #[test]
    fn rejects_a_limit_outside_the_range() {
        assert!(Pagination::<IdKeyset>::new(0, None).is_err());
        assert!(Pagination::<IdKeyset>::new(MAX_LIMIT + 1, None).is_err());
        assert!(Pagination::<IdKeyset>::new(1, None).is_ok());
        assert!(Pagination::<IdKeyset>::new(MAX_LIMIT, None).is_ok());
    }

    #[test]
    fn deserializes_the_query_shape() {
        let page: Pagination<IdKeyset> = serde_json::from_str(r#"{"limit":10}"#).unwrap();
        assert_eq!(page.limit(), 10);
        assert!(page.after().is_none());

        let cursor = Cursor::encode(&IdKeyset { id: 7 }).unwrap();
        let json = format!(r#"{{"limit":10,"after":"{cursor}"}}"#);
        let page: Pagination<IdKeyset> = serde_json::from_str(&json).unwrap();
        assert_eq!(page.after(), Some(&IdKeyset { id: 7 }));

        assert!(serde_json::from_str::<Pagination<IdKeyset>>(r#"{"limit":0}"#).is_err());
        assert!(serde_json::from_str::<Pagination<IdKeyset>>(r#"{"limit":101}"#).is_err());
        assert!(serde_json::from_str::<Pagination<IdKeyset>>(r#"{"limit":"ten"}"#).is_err());
    }

    #[test]
    fn cursor_round_trips_and_checks_kind_and_version() {
        let cursor = Cursor::encode(&IdKeyset { id: 7 }).unwrap();
        assert_eq!(cursor.decode::<IdKeyset>().unwrap(), IdKeyset { id: 7 });

        assert!(matches!(
            cursor.decode::<OtherKeyset>(),
            Err(CursorError::KindMismatch)
        ));

        assert!(matches!(
            Cursor::decode_token::<IdKeyset>("not a cursor"),
            Err(CursorError::Malformed)
        ));

        let envelope = Envelope {
            v: CURSOR_VERSION + 1,
            k: IdKeyset::KIND.to_string(),
            p: serde_json::json!({ "id": 7 }),
        };

        let token = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&envelope).unwrap());

        assert!(matches!(
            Cursor::decode_token::<IdKeyset>(&token),
            Err(CursorError::UnsupportedVersion)
        ));
    }

    #[test]
    fn overfetch_reports_the_last_retained_cursor() {
        let cursor = Cursor::encode(&IdKeyset { id: 2 }).unwrap();

        let page = Page::from_overfetch(vec![1, 2, 3], 2, cursor_of).unwrap();
        assert_eq!(page.items(), [1, 2]);
        assert_eq!(page.next_cursor(), Some(cursor.clone()));

        let last = Page::from_overfetch(vec![1, 2], 2, cursor_of).unwrap();
        assert_eq!(last.items(), [1, 2]);
        assert!(last.next_cursor().is_none());
    }

    #[test]
    fn overfetch_propagates_cursor_errors() {
        let error =
            Page::from_overfetch(vec![1, 2, 3], 2, |_| Err(CursorError::Malformed)).unwrap_err();

        assert!(matches!(error, CursorError::Malformed));
    }
}
