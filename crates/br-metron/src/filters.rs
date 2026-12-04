//! Query parameters of the list endpoints; unset fields are not sent. Dates are `YYYY-MM-DD`,
//! `modified_gt` is an ISO 8601 datetime, and `page` starts at 1.

use serde::{Serialize, Serializer};

/// Filter of the arc, character, creator, imprint and team lists.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ResourceFilter {
    pub name: Option<String>,
    pub modified_gt: Option<String>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    pub page: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PublisherFilter {
    pub name: Option<String>,
    pub alt_names: Option<String>,
    pub q: Option<String>,
    pub modified_gt: Option<String>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    pub page: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct UniverseFilter {
    pub name: Option<String>,
    pub designation: Option<String>,
    pub modified_gt: Option<String>,
    pub page: Option<u32>,
}

/// Filter of the role and series type lists.
#[derive(Debug, Clone, Default, Serialize)]
pub struct NameFilter {
    pub name: Option<String>,
    pub modified_gt: Option<String>,
    pub page: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct IssueFilter {
    pub number: Option<String>,
    pub alt_number: Option<String>,

    pub series_id: Option<u64>,
    pub series_name: Option<String>,
    pub series_alt_names: Option<String>,
    pub series_q: Option<String>,
    pub series_volume: Option<u32>,
    pub series_year_began: Option<u32>,

    pub publisher_id: Option<u64>,
    pub publisher_name: Option<String>,
    pub imprint_id: Option<u64>,
    pub imprint_name: Option<String>,

    pub cover_year: Option<u32>,
    pub cover_month: Option<u32>,
    pub cover_date_range_after: Option<String>,
    pub cover_date_range_before: Option<String>,
    pub store_date: Option<String>,
    pub store_date_range_after: Option<String>,
    pub store_date_range_before: Option<String>,
    pub foc_date: Option<String>,
    pub foc_date_range_after: Option<String>,
    pub foc_date_range_before: Option<String>,

    pub sku: Option<String>,
    pub upc: Option<String>,
    pub upc_starts_with: Option<String>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    pub missing_cv_id: Option<bool>,
    pub missing_gcd_id: Option<bool>,

    /// The perceptual hash of a cover, computed by the caller.
    pub cover_hash: Option<String>,
    /// A 16-character hex hash; results come closest first.
    pub cover_hash_near: Option<String>,
    /// 0 to 20, default 10; only affects `cover_hash_near`.
    pub cover_hash_max_distance: Option<u32>,

    pub rating: Option<String>,
    pub desc_is_solicitation: Option<bool>,
    pub creator_id: Option<u64>,
    /// Any of these roles.
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "comma_separated"
    )]
    pub role_id: Vec<u64>,
    pub character_id: Option<u64>,
    pub team_id: Option<u64>,
    pub universe_id: Option<u64>,
    pub modified_gt: Option<String>,
    pub page: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SeriesFilter {
    pub name: Option<String>,
    pub alt_names: Option<String>,
    pub q: Option<String>,
    pub publisher_id: Option<u64>,
    pub publisher_name: Option<String>,
    pub imprint_id: Option<u64>,
    pub imprint_name: Option<String>,
    pub series_type_id: Option<u64>,
    pub series_type: Option<String>,
    pub status: Option<SeriesStatus>,
    pub language: Option<String>,
    pub volume: Option<u32>,
    pub year_began: Option<u32>,
    pub year_end: Option<u32>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    pub missing_cv_id: Option<bool>,
    pub missing_gcd_id: Option<bool>,
    pub creator_id: Option<u64>,
    /// Any of these roles.
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "comma_separated"
    )]
    pub role_id: Vec<u64>,
    pub character_id: Option<u64>,
    pub team_id: Option<u64>,
    pub universe_id: Option<u64>,
    pub modified_gt: Option<String>,
    pub page: Option<u32>,
}

/// Filtered by number, although responses carry the label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesStatus {
    Cancelled = 1,
    Completed = 2,
    Hiatus = 3,
    Ongoing = 4,
}

impl Serialize for SeriesStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(*self as u8)
    }
}

fn comma_separated<S: Serializer>(ids: &[u64], serializer: S) -> Result<S::Ok, S::Error> {
    let ids: Vec<String> = ids.iter().map(u64::to_string).collect();
    serializer.serialize_str(&ids.join(","))
}
