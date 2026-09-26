// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Cursor pagination: the validated request ([`Pagination`]) and its result
//! ([`Page`]), shared by every layer that can return an unbounded list.
//!
//! Pages are keyset-paginated on the row's `id`. Every id is a uuid v7, so id
//! order is creation order; lists are newest first (`ORDER BY id DESC`), and a
//! page is the rows strictly before the previous page's last id
//! (`WHERE id < $cursor`). A repository over-fetches one extra row to detect a
//! next page and reports the last returned id as [`Page::next_cursor`]. A limit
//! outside `1..=MAX_LIMIT` is rejected, so no caller can request an unbounded
//! list.

use serde::{Deserialize, Deserializer, Serialize, de};
use std::str::FromStr;

use crate::error::Error;
use crate::utils::uuid::UuidV7;

/// The page size used when a request omits `limit`.
pub const DEFAULT_LIMIT: u8 = 25;

/// The largest page size a request may ask for.
pub const MAX_LIMIT: u8 = 100;

// The over-fetch probe is `limit + 1`, so the cap must leave headroom.
const _: () = assert!(MAX_LIMIT < u8::MAX);

/// A requested page size outside `1..=MAX_LIMIT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("limit must be between 1 and {MAX_LIMIT}")]
pub struct InvalidLimit;

/// A keyset-paginated request: at most `limit` rows strictly after `after`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "openapi", derive(utoipa::IntoParams))]
#[cfg_attr(feature = "openapi", into_params(parameter_in = Query))]
pub struct Pagination {
    /// The maximum number of rows to return.
    #[cfg_attr(
        feature = "openapi",
        param(required = false, default = 25, minimum = 1, maximum = 100)
    )]
    limit: u8,
    /// The cursor to page after, if any.
    after: Option<Cursor>,
}

impl Pagination {
    /// The first page: [`DEFAULT_LIMIT`] rows and no cursor.
    pub fn first() -> Self {
        Self {
            limit: DEFAULT_LIMIT,
            after: None,
        }
    }

    /// Build a request, rejecting a limit outside `1..=MAX_LIMIT`.
    pub fn new(limit: u8, after: Option<Cursor>) -> Result<Self, InvalidLimit> {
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

    /// The cursor to page after, if any.
    pub fn after(&self) -> Option<&Cursor> {
        self.after.as_ref()
    }
}

impl Default for Pagination {
    fn default() -> Self {
        Self::first()
    }
}

/// The `limit`/`after` wire shape, before the limit is validated.
#[derive(Deserialize)]
struct RawPagination {
    limit: Option<u8>,
    after: Option<Cursor>,
}

impl<'de> Deserialize<'de> for Pagination {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawPagination::deserialize(deserializer)?;
        Pagination::new(raw.limit.unwrap_or(DEFAULT_LIMIT), raw.after).map_err(de::Error::custom)
    }
}

/// An opaque keyset position: the last id of the previous page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(value_type = String))]
#[cfg_attr(
    feature = "openapi",
    schema(
        description = "An opaque cursor into the list; pass it back unchanged as `after` to fetch the next page."
    )
)]
pub struct Cursor(UuidV7);

impl Cursor {
    /// Wrap a uuid v7 position.
    pub fn new(id: UuidV7) -> Self {
        Self(id)
    }

    /// The wrapped uuid v7.
    pub fn as_uuid_v7(&self) -> UuidV7 {
        self.0
    }

    /// The wrapped [`uuid::Uuid`].
    pub fn as_uuid(&self) -> ::uuid::Uuid {
        self.0.as_uuid()
    }
}

impl From<UuidV7> for Cursor {
    fn from(id: UuidV7) -> Self {
        Self(id)
    }
}

impl FromStr for Cursor {
    type Err = crate::utils::uuid::NotUuidV7;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(UuidV7::from_str(value)?))
    }
}

impl std::fmt::Display for Cursor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0.to_string())
    }
}

/// A keyset page: its rows and the cursor for the next page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    items: Vec<T>,
    next_cursor: Option<Cursor>,
}

impl<T> Page<T> {
    /// Build a page from a `limit + 1` over-fetch.
    ///
    /// When more than `limit` rows are present, the extra row is dropped and
    /// the last retained row's cursor (via `cursor_of`) becomes the page's
    /// `next_cursor`.
    pub fn from_overfetch(
        mut items: Vec<T>,
        limit: u8,
        cursor_of: impl FnOnce(&T) -> Cursor,
    ) -> Self {
        let limit = usize::from(limit);

        let next_cursor = if items.len() > limit {
            items.truncate(limit);
            items.last().map(cursor_of)
        } else {
            None
        };

        Self { items, next_cursor }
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
        self.next_cursor
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn default_is_the_first_page() {
        let page = Pagination::default();
        assert_eq!(page.limit(), DEFAULT_LIMIT);
        assert!(page.after().is_none());
        assert_eq!(page.fetch_limit(), u64::from(DEFAULT_LIMIT) + 1);
    }

    #[test]
    fn rejects_a_limit_outside_the_range() {
        assert!(Pagination::new(0, None).is_err());
        assert!(Pagination::new(MAX_LIMIT + 1, None).is_err());
        assert!(Pagination::new(1, None).is_ok());
        assert!(Pagination::new(MAX_LIMIT, None).is_ok());
    }

    #[test]
    fn deserializes_the_query_shape() {
        let page: Pagination = serde_json::from_str(r#"{"limit":10}"#).unwrap();
        assert_eq!(page.limit(), 10);
        assert!(page.after().is_none());

        assert!(serde_json::from_str::<Pagination>(r#"{"limit":0}"#).is_err());
        assert!(serde_json::from_str::<Pagination>(r#"{"limit":101}"#).is_err());
        assert!(serde_json::from_str::<Pagination>(r#"{"limit":256}"#).is_err());
    }

    #[test]
    fn cursor_round_trips_by_id() {
        let id = UuidV7::now();
        let cursor = Cursor::new(id);

        assert_eq!(Cursor::from_str(&cursor.to_string()).unwrap(), cursor);
        assert_eq!(cursor.as_uuid(), id.as_uuid());
    }

    #[test]
    fn overfetch_reports_the_last_retained_cursor() {
        let cursor = Cursor::new(UuidV7::now());

        let page = Page::from_overfetch(vec![1, 2, 3], 2, |_| cursor);
        assert_eq!(page.items(), [1, 2]);
        assert_eq!(page.next_cursor(), Some(cursor));

        let last = Page::from_overfetch(vec![1, 2], 2, |_| cursor);
        assert_eq!(last.items(), [1, 2]);
        assert!(last.next_cursor().is_none());
    }
}
