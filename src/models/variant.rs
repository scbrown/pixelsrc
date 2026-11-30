//! Variant type for palette and token modifications.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::transform::TransformSpec;

/// A variant is a palette-only modification of a base sprite.
///
/// Variants allow creating color variations of sprites without duplicating
/// the region data. The variant copies the base sprite's regions and applies
/// palette overrides and token remapping.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Variant {
    pub name: String,
    pub base: String,
    #[serde(default)]
    pub palette: HashMap<String, String>,
    /// Map source region tokens to tokens in the effective palette.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub tokens: HashMap<String, String>,
    /// Transforms to apply when resolving this variant
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub transform: Option<Vec<TransformSpec>>,
}
