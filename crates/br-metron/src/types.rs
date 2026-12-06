//! Response shapes. Unknown fields are ignored. Optional text and lists that are missing or
//! null come back empty; optional values and images that are null or empty come back `None`.
//! Dates are `YYYY-MM-DD`, `modified` is ISO 8601, and `image` is a URL.

use serde::{Deserialize, Deserializer};

/// One page of a list.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Page<T> {
    /// Results across all pages.
    pub count: u64,
    pub results: Vec<T>,
    #[serde(rename = "next", default, deserialize_with = "is_present")]
    pub has_next: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Ref {
    pub id: u64,
    pub name: String,
}

/// An item of the arc, character, creator, imprint, publisher, team and universe lists.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ListRef {
    pub id: u64,
    pub name: String,
    pub modified: String,
}

/// Where descriptive content was adapted from; some licenses require crediting it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Attribution {
    pub source: String,
    pub url: String,
}

/// An item of the issue list and of every `issue_list`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct IssueSummary {
    pub id: u64,
    pub series: IssueSummarySeries,
    #[serde(default, deserialize_with = "or_default")]
    pub number: String,
    /// Display string.
    #[serde(default, deserialize_with = "or_default")]
    pub issue: String,
    pub cover_date: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub store_date: Option<String>,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub cover_hash: String,
    pub modified: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct IssueSummarySeries {
    pub id: u64,
    pub name: String,
    pub volume: u32,
    pub year_began: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Issue {
    pub id: u64,
    pub publisher: Ref,
    pub imprint: Option<Ref>,
    pub series: IssueSeries,
    #[serde(default, deserialize_with = "or_default")]
    pub number: String,
    #[serde(default, deserialize_with = "or_default")]
    pub alt_number: String,
    /// Collection title.
    #[serde(default, deserialize_with = "or_default")]
    pub title: String,
    /// Story titles.
    #[serde(default, deserialize_with = "or_default")]
    pub name: Vec<String>,
    pub cover_date: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub store_date: Option<String>,
    #[serde(default, deserialize_with = "non_empty")]
    pub foc_date: Option<String>,
    /// Decimal.
    #[serde(default, deserialize_with = "non_empty")]
    pub price: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub price_currency: String,
    pub rating: Ref,
    #[serde(default, deserialize_with = "or_default")]
    pub sku: String,
    #[serde(default, deserialize_with = "or_default")]
    pub isbn: String,
    #[serde(default, deserialize_with = "or_default")]
    pub upc: String,
    /// Page count.
    pub page: Option<u32>,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "or_default")]
    pub desc_is_solicitation: bool,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub cover_hash: String,
    pub average_rating: Option<f64>,
    #[serde(default, deserialize_with = "or_default")]
    pub rating_count: u32,
    #[serde(default, deserialize_with = "or_default")]
    pub arcs: Vec<ListRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub characters: Vec<ListRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub teams: Vec<ListRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub universes: Vec<ListRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub credits: Vec<Credit>,
    #[serde(default, deserialize_with = "or_default")]
    pub reprints: Vec<Reprint>,
    #[serde(default, deserialize_with = "or_default")]
    pub variants: Vec<Variant>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct IssueSeries {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub alt_names: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub sort_name: String,
    pub volume: u32,
    pub year_began: u32,
    pub series_type: Ref,
    #[serde(default, deserialize_with = "or_default")]
    pub genres: Vec<Ref>,
    #[serde(default, deserialize_with = "or_default")]
    pub language: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Credit {
    /// The creator's id.
    pub id: u64,
    /// The creator's name.
    pub creator: String,
    #[serde(default, deserialize_with = "or_default")]
    pub role: Vec<Ref>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Reprint {
    pub id: u64,
    pub issue: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Variant {
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub price: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub sku: String,
    #[serde(default, deserialize_with = "or_default")]
    pub upc: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
}

/// An item of the series list and of `series_list`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SeriesSummary {
    pub id: u64,
    /// Display string, such as `Name (2018)`.
    pub series: String,
    pub year_began: u32,
    pub year_end: Option<u32>,
    pub volume: u32,
    #[serde(default, deserialize_with = "or_default")]
    pub issue_count: u32,
    pub publisher: Ref,
    pub series_type: Ref,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    pub modified: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Series {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub sort_name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub alt_names: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub language: String,
    pub volume: u32,
    pub series_type: Ref,
    /// A label such as `Ongoing`.
    #[serde(default, deserialize_with = "or_default")]
    pub status: String,
    pub publisher: Ref,
    pub imprint: Option<Ref>,
    pub year_began: u32,
    pub year_end: Option<u32>,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "or_default")]
    pub issue_count: u32,
    #[serde(default, deserialize_with = "or_default")]
    pub genres: Vec<Ref>,
    #[serde(default, deserialize_with = "or_default")]
    pub associated: Vec<AssociatedSeries>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AssociatedSeries {
    pub id: u64,
    pub series: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Arc {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Character {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub alias: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub creators: Vec<ListRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub teams: Vec<ListRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub universes: Vec<ListRef>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Creator {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub alias: Vec<String>,
    #[serde(default, deserialize_with = "non_empty")]
    pub birth: Option<String>,
    #[serde(default, deserialize_with = "non_empty")]
    pub death: Option<String>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Team {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub creators: Vec<ListRef>,
    #[serde(default, deserialize_with = "or_default")]
    pub universes: Vec<ListRef>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Universe {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    pub publisher: Ref,
    #[serde(default, deserialize_with = "or_default")]
    pub designation: String,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Publisher {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub alt_names: Vec<String>,
    pub founded: Option<u32>,
    #[serde(default, deserialize_with = "or_default")]
    pub country: String,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Imprint {
    pub id: u64,
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub desc: String,
    #[serde(default, deserialize_with = "non_empty")]
    pub image: Option<String>,
    pub publisher: Ref,
    pub founded: Option<u32>,
    pub cv_id: Option<u64>,
    pub gcd_id: Option<u64>,
    #[serde(default, deserialize_with = "or_default")]
    pub resource_url: String,
    pub modified: String,
    #[serde(default, deserialize_with = "or_default")]
    pub attribution: Vec<Attribution>,
}

fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

fn non_empty<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.filter(|s| !s.is_empty()))
}

fn is_present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.is_some_and(|s| !s.is_empty()))
}
