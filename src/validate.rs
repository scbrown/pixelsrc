//! Validation logic for Pixelsrc files
//!
//! Provides semantic validation beyond basic JSON parsing, checking for
//! common mistakes like undefined tokens and invalid colors.

use crate::color::parse_color;
use crate::models::{
    Import, Palette, PaletteRef, Particle, Relationship, RelationshipType, TtpObject,
};
use crate::palette_parser::{PaletteParser, ParseMode};
use crate::registry::{PaletteRegistry, SpriteRegistry};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use thiserror::Error;

/// Error type for validation operations.
#[derive(Debug, Error)]
pub enum ValidateError {
    /// IO error during file operations
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

/// Result type alias for validation operations.
pub type Result<T> = std::result::Result<T, ValidateError>;

/// Severity of a validation issue
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl std::fmt::Display for Severity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Severity::Error => write!(f, "ERROR"),
            Severity::Warning => write!(f, "WARNING"),
        }
    }
}

/// Type of validation issue
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueType {
    /// Invalid JSON syntax on a line
    JsonSyntax,
    /// Line is valid JSON but missing the "type" field
    MissingType,
    /// Line has a "type" field but value is not recognized
    UnknownType,
    /// Token used in region but not defined in palette
    UndefinedToken,
    /// Sprite references a palette that doesn't exist
    MissingPalette,
    /// Color value is not valid hex format
    InvalidColor,
    /// Multiple objects with the same name
    DuplicateName,
    /// Role references a token not defined in palette colors
    InvalidRoleToken,
    /// Relationship references a token that doesn't exist
    InvalidRelationshipTarget,
    /// Circular dependency in derives-from relationships
    CircularDependency,
    /// Region 'within' constraint references non-existent token
    InvalidWithinReference,
    /// Region 'adjacent-to' constraint references non-existent token
    InvalidAdjacentReference,
    /// Relationship references a non-existent token
    InvalidRelationshipReference,
    /// Circular relationship detected (e.g., A within B, B within A)
    CircularRelationship,
    /// Constraint validation is uncertain (e.g., overlapping regions)
    UncertainConstraint,
    /// Range validation (reused for constraint checking)
    RangeValidation,
    /// Sprite has no regions defined or state-rules has no rules
    EmptyGrid,
    /// Import target file or item could not be resolved
    UnresolvedImport,
    /// Import declaration imports items that are never used in the file
    UnusedImport,
    /// Import alias or imported name shadows a locally defined name
    ShadowedImport,
    /// The same region key appears twice in one sprite (earlier one is lost)
    DuplicateRegionKey,
    /// A region path cannot be parsed by the supported path grammar
    InvalidPath,
    /// A region resolves to zero pixels
    EmptyRegion,
    /// A region has pixels outside the sprite canvas (silently clipped at render)
    OutOfCanvas,
    /// A region field that parses but has no effect on the rendered pixels
    IgnoredModifier,
    /// A region field that no region supports, such as a misspelled name
    UnknownField,
    /// A region `transform` string that cannot be applied exactly (e.g. a
    /// rotation that is not a multiple of 90deg)
    InvalidTransform,
    /// A palette token is never used by any region of the sprites that use the palette
    UnusedToken,
}

impl std::fmt::Display for IssueType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IssueType::JsonSyntax => write!(f, "json_syntax"),
            IssueType::MissingType => write!(f, "missing_type"),
            IssueType::UnknownType => write!(f, "unknown_type"),
            IssueType::UndefinedToken => write!(f, "undefined_token"),
            IssueType::MissingPalette => write!(f, "missing_palette"),
            IssueType::InvalidColor => write!(f, "invalid_color"),
            IssueType::DuplicateName => write!(f, "duplicate_name"),
            IssueType::InvalidRoleToken => write!(f, "invalid_role_token"),
            IssueType::InvalidRelationshipTarget => write!(f, "invalid_relationship_target"),
            IssueType::CircularDependency => write!(f, "circular_dependency"),
            IssueType::InvalidWithinReference => write!(f, "invalid_within_ref"),
            IssueType::InvalidAdjacentReference => write!(f, "invalid_adjacent_ref"),
            IssueType::InvalidRelationshipReference => write!(f, "invalid_relationship_ref"),
            IssueType::CircularRelationship => write!(f, "circular_relationship"),
            IssueType::UncertainConstraint => write!(f, "uncertain_constraint"),
            IssueType::RangeValidation => write!(f, "range_validation"),
            IssueType::EmptyGrid => write!(f, "empty_grid"),
            IssueType::UnresolvedImport => write!(f, "unresolved_import"),
            IssueType::UnusedImport => write!(f, "unused_import"),
            IssueType::ShadowedImport => write!(f, "shadowed_import"),
            IssueType::DuplicateRegionKey => write!(f, "duplicate_region_key"),
            IssueType::InvalidPath => write!(f, "invalid_path"),
            IssueType::EmptyRegion => write!(f, "empty_region"),
            IssueType::OutOfCanvas => write!(f, "out_of_canvas"),
            IssueType::IgnoredModifier => write!(f, "ignored_modifier"),
            IssueType::UnknownField => write!(f, "unknown_field"),
            IssueType::InvalidTransform => write!(f, "invalid_transform"),
            IssueType::UnusedToken => write!(f, "unused_token"),
        }
    }
}

/// Scan the raw JSON5 text of a sprite object for duplicate keys inside its
/// top-level `regions` object. Deserialization keeps only the last value for
/// a repeated key, so this is unrecoverable downstream — it must be caught
/// on the raw text. String-, escape- and comment-aware; nested objects
/// (region definitions) are skipped by depth tracking.
pub(crate) fn duplicate_region_keys(content: &str) -> Vec<String> {
    #[derive(PartialEq)]
    enum Mode {
        Seeking,   // looking for the `regions` key at sprite depth
        InRegions, // collecting keys at regions depth
        Done,
    }

    let mut mode = Mode::Seeking;
    let mut depth: i32 = 0;
    let mut regions_depth: i32 = 0;
    let mut in_string = false;
    let mut string_quote = '"';
    let mut escaped = false;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut prev: Option<char> = None;
    let mut token = String::new(); // last bare-word or string literal seen
    let mut expecting_key = false;
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut duplicates: Vec<String> = Vec::new();

    for ch in content.chars() {
        if in_line_comment {
            if ch == '\n' {
                in_line_comment = false;
            }
            prev = Some(ch);
            continue;
        }
        if in_block_comment {
            if prev == Some('*') && ch == '/' {
                in_block_comment = false;
            }
            prev = Some(ch);
            continue;
        }
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == string_quote {
                in_string = false;
            } else {
                token.push(ch);
            }
            prev = Some(ch);
            continue;
        }
        match ch {
            '/' if prev == Some('/') => {
                in_line_comment = true;
                token.clear();
            }
            '*' if prev == Some('/') => in_block_comment = true,
            '"' | '\'' => {
                in_string = true;
                string_quote = ch;
                token.clear();
            }
            '{' => {
                depth += 1;
                if mode == Mode::InRegions && depth == regions_depth {
                    expecting_key = true;
                }
                token.clear();
            }
            '}' => {
                depth -= 1;
                if mode == Mode::InRegions && depth < regions_depth {
                    mode = Mode::Done; // the regions object itself closed
                }
                token.clear();
            }
            ':' => {
                match mode {
                    Mode::Seeking if token == "regions" && depth == 1 => {
                        mode = Mode::InRegions;
                        regions_depth = depth + 1; // keys live one level in
                    }
                    Mode::InRegions
                        if expecting_key && depth == regions_depth && !token.is_empty() =>
                    {
                        let count = seen.entry(token.clone()).or_insert(0);
                        *count += 1;
                        if *count == 2 {
                            duplicates.push(token.clone());
                        }
                        expecting_key = false;
                    }
                    _ => {}
                }
                token.clear();
            }
            ',' => {
                if mode == Mode::InRegions && depth == regions_depth {
                    expecting_key = true;
                }
                token.clear();
            }
            c if c.is_alphanumeric() || c == '_' || c == '-' || c == '$' => token.push(c),
            c if c.is_whitespace() => {}
            _ => token.clear(),
        }
        prev = Some(ch);
        if matches!(mode, Mode::Done) {
            break;
        }
    }

    duplicates
}

/// A validation issue found in the input
#[derive(Debug, Clone)]
pub struct ValidationIssue {
    /// Line number (1-indexed) where the issue was found
    pub line: usize,
    /// Severity of the issue
    pub severity: Severity,
    /// Type of issue
    pub issue_type: IssueType,
    /// Human-readable message describing the issue
    pub message: String,
    /// Optional suggestion for fixing the issue (e.g., "did you mean?")
    pub suggestion: Option<String>,
    /// Additional context (e.g., sprite name, palette name)
    pub context: Option<String>,
}

impl ValidationIssue {
    /// Create a new error
    pub fn error(line: usize, issue_type: IssueType, message: impl Into<String>) -> Self {
        Self {
            line,
            severity: Severity::Error,
            issue_type,
            message: message.into(),
            suggestion: None,
            context: None,
        }
    }

    /// Create a new warning
    pub fn warning(line: usize, issue_type: IssueType, message: impl Into<String>) -> Self {
        Self {
            line,
            severity: Severity::Warning,
            issue_type,
            message: message.into(),
            suggestion: None,
            context: None,
        }
    }

    /// Add a suggestion to this issue
    pub fn with_suggestion(mut self, suggestion: impl Into<String>) -> Self {
        self.suggestion = Some(suggestion.into());
        self
    }

    /// Add context to this issue
    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        self.context = Some(context.into());
        self
    }
}

/// Tracks an import declaration for unused-import detection.
#[derive(Debug, Clone)]
struct TrackedImport {
    /// Line number where the import was declared
    line: usize,
    /// The import declaration
    import: Import,
    /// Whether any item from this import has been referenced
    used: bool,
}

/// Validator for Pixelsrc files
pub struct Validator {
    /// Collected validation issues
    issues: Vec<ValidationIssue>,
    /// Known palette names -> set of defined tokens
    palettes: HashMap<String, HashSet<String>>,
    /// Built-in palette names
    builtin_palettes: HashSet<String>,
    /// Known sprite names (for duplicate detection)
    sprite_names: HashSet<String>,
    /// Known animation names
    animation_names: HashSet<String>,
    /// Known composition names
    composition_names: HashSet<String>,
    /// Known variant names
    variant_names: HashSet<String>,
    /// Known palette names (for duplicate detection)
    palette_names: HashSet<String>,
    /// Import declarations found in the file (for unused-import detection)
    tracked_imports: Vec<TrackedImport>,
    /// All locally defined names (for shadowed-import detection)
    local_names: HashSet<String>,
    /// Names imported via import declarations (import alias → items)
    imported_names: HashSet<String>,
    /// Line where each local palette was declared (for unused-token reporting)
    palette_lines: HashMap<String, usize>,
    /// Tokens actually referenced by sprites, per named palette
    used_palette_tokens: HashMap<String, HashSet<String>>,
    /// Each sprite's (own named palette, `extends` target) for resolving the
    /// effective palette of a sprite that omits its palette via `extends`.
    sprite_palette_chain: HashMap<String, (Option<String>, Option<String>)>,
    /// Preserve definitions until end-of-file so token usage follows the same
    /// source/extends/variant geometry resolution as rendering, including forward references.
    token_sprites: SpriteRegistry,
    token_palettes: PaletteRegistry,
    variant_lines: HashMap<String, usize>,
    /// Sprites with `extends`, whose `from` references may name inherited regions.
    extending_sprites: Vec<(usize, String)>,
}

/// Names of the regions that read, directly or through each other, a region
/// that is not in `regions`.
fn regions_reading_others(
    regions: &indexmap::IndexMap<String, crate::models::RegionDef>,
) -> HashSet<&str> {
    let mut found: HashSet<&str> = HashSet::new();
    loop {
        let before = found.len();
        for (name, region) in regions {
            let mut refs = Vec::new();
            crate::structured::region_references(region, &mut refs);
            if refs.iter().any(|r| !regions.contains_key(*r) || found.contains(r)) {
                found.insert(name);
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

impl Default for Validator {
    fn default() -> Self {
        Self::new()
    }
}

impl Validator {
    /// Create a new validator
    pub fn new() -> Self {
        // Initialize with built-in palette names
        let builtin_palettes: HashSet<String> =
            crate::palettes::list_builtins().into_iter().map(|s| format!("@{}", s)).collect();

        Self {
            issues: Vec::new(),
            palettes: HashMap::new(),
            builtin_palettes,
            sprite_names: HashSet::new(),
            animation_names: HashSet::new(),
            composition_names: HashSet::new(),
            variant_names: HashSet::new(),
            palette_names: HashSet::new(),
            tracked_imports: Vec::new(),
            local_names: HashSet::new(),
            imported_names: HashSet::new(),
            palette_lines: HashMap::new(),
            used_palette_tokens: HashMap::new(),
            sprite_palette_chain: HashMap::new(),
            token_sprites: SpriteRegistry::new(),
            token_palettes: PaletteRegistry::new(),
            variant_lines: HashMap::new(),
            extending_sprites: Vec::new(),
        }
    }

    /// Validate a single line of input
    pub fn validate_line(&mut self, line_number: usize, content: &str) {
        // Skip empty lines
        if content.trim().is_empty() {
            return;
        }

        // Check 1: JSON5 syntax
        let json_value: Value = match json5::from_str(content) {
            Ok(v) => v,
            Err(e) => {
                self.issues.push(ValidationIssue::error(
                    line_number,
                    IssueType::JsonSyntax,
                    format!("Invalid JSON5: {}", e),
                ));
                return;
            }
        };

        // Check 2: Missing type field
        let obj = match json_value.as_object() {
            Some(obj) => obj,
            None => {
                self.issues.push(ValidationIssue::error(
                    line_number,
                    IssueType::JsonSyntax,
                    "Line must be a JSON object",
                ));
                return;
            }
        };

        let type_value = match obj.get("type") {
            Some(t) => t,
            None => {
                self.issues.push(ValidationIssue::error(
                    line_number,
                    IssueType::MissingType,
                    "Missing required \"type\" field",
                ));
                return;
            }
        };

        let type_str = match type_value.as_str() {
            Some(s) => s,
            None => {
                self.issues.push(ValidationIssue::error(
                    line_number,
                    IssueType::MissingType,
                    "\"type\" field must be a string",
                ));
                return;
            }
        };

        // Check 3: Unknown type
        let valid_types = [
            "palette",
            "sprite",
            "animation",
            "composition",
            "variant",
            "import",
            "transform",
            "particle",
            "state-rules",
        ];
        if !valid_types.contains(&type_str) {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::UnknownType,
                    format!("Unknown type \"{}\"", type_str),
                )
                .with_suggestion(format!("Valid types are: {}", valid_types.join(", "))),
            );
            return;
        }

        // Now parse as TtpObject for semantic validation
        let ttp_obj: TtpObject = match json5::from_str(content) {
            Ok(obj) => obj,
            Err(e) => {
                // This shouldn't happen if type is valid, but handle gracefully
                self.issues.push(ValidationIssue::error(
                    line_number,
                    IssueType::JsonSyntax,
                    format!("Failed to parse {}: {}", type_str, e),
                ));
                return;
            }
        };

        // Validate based on object type
        match ttp_obj {
            TtpObject::Palette(palette) => {
                self.validate_palette(line_number, &palette);
                self.token_palettes.register(palette);
            }
            TtpObject::Sprite(sprite) => {
                // Duplicate region keys are unrecoverable after JSON5
                // deserialization (last key silently wins), so scan the raw
                // text — losing a region to a duplicate key is the most
                // common silent data-loss in practice.
                for dup in duplicate_region_keys(content) {
                    self.issues.push(
                        ValidationIssue::warning(
                            line_number,
                            IssueType::DuplicateRegionKey,
                            format!(
                                "Region key {:?} appears more than once — earlier definitions are silently discarded",
                                dup
                            ),
                        )
                        .with_context(format!("sprite \"{}\"", sprite.name))
                        .with_suggestion("give each visual component a unique token (e.g. wing, wing_hi)".to_string()),
                    );
                }
                self.validate_sprite(line_number, &sprite);
                self.token_sprites.register_sprite(sprite);
            }
            TtpObject::Animation(animation) => {
                self.validate_animation(line_number, &animation.name);
                if let Err(error) = crate::attachments::validate(animation.attachments()) {
                    self.issues.push(ValidationIssue::warning(
                        line_number,
                        IssueType::RangeValidation,
                        format!("animation '{}': {error}", animation.name),
                    ));
                }
                if animation.keyframes.is_some() {
                    if let Err(error) = crate::keyframes::Timeline::new(&animation) {
                        self.issues.push(ValidationIssue::warning(
                            line_number,
                            IssueType::RangeValidation,
                            format!("animation '{}': {error}", animation.name),
                        ));
                    }
                }
            }
            TtpObject::Composition(composition) => {
                self.validate_composition(line_number, &composition.name);
            }
            TtpObject::Variant(variant) => {
                self.validate_variant(line_number, &variant.name, &variant.palette);
                self.variant_lines.insert(variant.name.clone(), line_number);
                self.sprite_palette_chain
                    .insert(variant.name.clone(), (None, Some(variant.base.clone())));
                self.token_sprites.register_variant(variant);
            }
            TtpObject::Particle(particle) => {
                self.validate_particle(line_number, &particle);
            }
            TtpObject::Transform(transform) => {
                self.validate_transform(line_number, &transform);
            }
            TtpObject::StateRules(state_rules) => {
                self.validate_state_rules(line_number, &state_rules);
            }
            TtpObject::Import(import) => {
                self.validate_import(line_number, &import);
            }
        }
    }

    /// Validate a user-defined transform
    fn validate_transform(&mut self, line_number: usize, transform: &crate::models::TransformDef) {
        // Check for duplicate name - transforms share namespace with other named objects
        if !self.sprite_names.insert(transform.name.clone()) {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::DuplicateName,
                    format!("Duplicate transform name \"{}\"", transform.name),
                )
                .with_context(format!("transform \"{}\"", transform.name)),
            );
        }

        // Validate keyframe frames if animation
        if let Some(frames) = transform.frames {
            if frames == 0 {
                self.issues.push(
                    ValidationIssue::warning(
                        line_number,
                        IssueType::RangeValidation,
                        "Transform has 0 frames".to_string(),
                    )
                    .with_context(format!("transform \"{}\"", transform.name)),
                );
            }
        }
    }

    /// Validate a state rules definition
    fn validate_state_rules(&mut self, line_number: usize, state_rules: &crate::state::StateRules) {
        // Check for duplicate name - state rules share namespace with other named objects
        if !self.sprite_names.insert(state_rules.name.clone()) {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::DuplicateName,
                    format!("Duplicate state-rules name \"{}\"", state_rules.name),
                )
                .with_context(format!("state-rules \"{}\"", state_rules.name)),
            );
        }

        // Warn if no rules defined
        if state_rules.rules.is_empty() {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::EmptyGrid,
                    "State rules has no rules defined".to_string(),
                )
                .with_context(format!("state-rules \"{}\"", state_rules.name)),
            );
        }
    }

    /// Validate an import declaration
    fn validate_import(&mut self, line_number: usize, import: &crate::models::Import) {
        let errors = import.validate();
        for error in errors {
            self.issues.push(
                ValidationIssue::error(line_number, IssueType::RangeValidation, error)
                    .with_context(format!("import from \"{}\"", import.from)),
            );
        }

        // Check if import alias shadows a locally defined name
        if let Some(ref alias) = import.alias {
            if self.local_names.contains(alias) {
                self.issues.push(
                    ValidationIssue::warning(
                        line_number,
                        IssueType::ShadowedImport,
                        format!("Import alias \"{}\" shadows locally defined name", alias),
                    )
                    .with_context(format!("import from \"{}\"", import.from)),
                );
            }
        }

        // Track for unused-import detection
        self.tracked_imports.push(TrackedImport {
            line: line_number,
            import: import.clone(),
            used: false,
        });

        // Track imported names for cross-reference
        if let Some(ref alias) = import.alias {
            self.imported_names.insert(alias.clone());
        }
        if let Some(ref palettes) = import.palettes {
            for name in palettes {
                self.imported_names.insert(name.clone());
            }
        }
        if let Some(ref sprites) = import.sprites {
            for name in sprites {
                self.imported_names.insert(name.clone());
            }
        }
        if let Some(ref transforms) = import.transforms {
            for name in transforms {
                self.imported_names.insert(name.clone());
            }
        }
        if let Some(ref animations) = import.animations {
            for name in animations {
                self.imported_names.insert(name.clone());
            }
        }
    }

    /// Validate a palette definition
    fn validate_palette(&mut self, line_number: usize, palette: &Palette) {
        let name = &palette.name;
        let colors = &palette.colors;
        // Track as a local name
        self.local_names.insert(name.to_string());
        self.palette_lines.insert(name.to_string(), line_number);
        // Check for duplicate name
        if !self.palette_names.insert(name.to_string()) {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::DuplicateName,
                    format!("Duplicate palette name \"{}\"", name),
                )
                .with_context(format!("palette \"{}\"", name)),
            );
        }

        // Resolve var() references before validating colors
        let parser = PaletteParser::new();
        let resolved = parser.resolve_to_strings(colors, ParseMode::Lenient);

        // Validate each color (using resolved values)
        let mut defined_tokens = HashSet::new();
        for (token, color) in colors {
            // Skip CSS variable definitions - they're not color tokens
            if token.starts_with("--") {
                continue;
            }
            defined_tokens.insert(token.clone());

            // Get the resolved color value (with var() expanded)
            let color_to_check = resolved
                .as_ref()
                .ok()
                .and_then(|r| r.colors.get(token))
                .map(|s| s.as_str())
                .unwrap_or(color);

            // Check color format
            if let Err(e) = parse_color(color_to_check) {
                self.issues.push(
                    ValidationIssue::error(
                        line_number,
                        IssueType::InvalidColor,
                        format!("Invalid color \"{}\" for token {}: {}", color, token, e),
                    )
                    .with_context(format!("palette \"{}\"", name)),
                );
            }
        }

        // Report any variable resolution warnings
        if let Ok(ref res) = resolved {
            for warning in &res.warnings {
                self.issues.push(
                    ValidationIssue::warning(
                        line_number,
                        IssueType::InvalidColor,
                        format!(
                            "Variable resolution warning for token {}: {}",
                            warning.token, warning.message
                        ),
                    )
                    .with_context(format!("palette \"{}\"", name)),
                );
            }
        }

        // Validate role token references
        if let Some(roles) = &palette.roles {
            for (token, role) in roles {
                if !defined_tokens.contains(token) {
                    self.issues.push(
                        ValidationIssue::error(
                            line_number,
                            IssueType::InvalidRoleToken,
                            format!("Role \"{}\" references undefined token {}", role, token),
                        )
                        .with_context(format!("palette \"{}\"", name)),
                    );
                }
            }
        }

        // Validate relationships
        if let Some(rels) = palette.relationships.as_ref() {
            self.validate_relationships(line_number, name, &defined_tokens, rels);
        }

        // Register palette tokens
        self.palettes.insert(name.to_string(), defined_tokens);
    }

    /// Validate palette relationships
    fn validate_relationships(
        &mut self,
        line_number: usize,
        palette_name: &str,
        defined_tokens: &HashSet<String>,
        relationships: &HashMap<String, Relationship>,
    ) {
        // Build derives-from graph for cycle detection
        let mut derives_from: HashMap<&str, &str> = HashMap::new();

        for (source_token, relationship) in relationships {
            // Check that source token exists
            if !defined_tokens.contains(source_token) {
                self.issues.push(
                    ValidationIssue::error(
                        line_number,
                        IssueType::InvalidRelationshipTarget,
                        format!(
                            "Relationship source token {} is not defined in palette",
                            source_token
                        ),
                    )
                    .with_context(format!("palette \"{}\"", palette_name)),
                );
            }

            // Check that target token exists
            if !defined_tokens.contains(&relationship.target) {
                self.issues.push(
                    ValidationIssue::error(
                        line_number,
                        IssueType::InvalidRelationshipTarget,
                        format!(
                            "Relationship target token {} is not defined in palette",
                            relationship.target
                        ),
                    )
                    .with_context(format!("palette \"{}\"", palette_name)),
                );
            }

            // Collect derives-from edges for cycle detection
            if relationship.relationship_type == RelationshipType::DerivesFrom {
                derives_from.insert(source_token.as_str(), relationship.target.as_str());
            }
        }

        // Check for circular dependencies in derives-from chains
        for start_token in derives_from.keys() {
            let mut visited = HashSet::new();
            let mut current = *start_token;

            while let Some(&next) = derives_from.get(current) {
                if !visited.insert(current) {
                    // We've seen this token before - cycle detected
                    self.issues.push(
                        ValidationIssue::error(
                            line_number,
                            IssueType::CircularDependency,
                            format!(
                                "Circular dependency in derives-from chain involving token {}",
                                current
                            ),
                        )
                        .with_context(format!("palette \"{}\"", palette_name)),
                    );
                    break;
                }
                current = next;
            }
        }
    }

    /// Check the `within` and `adjacent-to` constraints of the named regions.
    ///
    /// `within` compares with the bounding box of its target, so a pupil may sit
    /// in the hole its eye leaves for it. `adjacent-to` accepts an overlap or
    /// any of the 8 neighbors.
    fn validate_region_constraints(
        &mut self,
        line_number: usize,
        sprite: &crate::models::Sprite,
        regions: &indexmap::IndexMap<String, crate::models::RegionDef>,
        rasterized: &HashMap<String, HashSet<(i32, i32)>>,
    ) {
        let context = format!("sprite \"{}\"", sprite.name);
        for (token, region) in regions {
            let pixels = &rasterized[token];
            for (field, target, missing) in [
                ("within", &region.within, IssueType::InvalidWithinReference),
                ("adjacent-to", &region.adjacent_to, IssueType::InvalidAdjacentReference),
            ] {
                let Some(target) = target else { continue };
                let Some(target_pixels) = rasterized.get(target) else {
                    // The base sprite may define the target.
                    if sprite.extends.is_none() {
                        self.issues.push(
                            ValidationIssue::warning(
                                line_number,
                                missing,
                                format!("Region {token} is {field} unknown region {target}"),
                            )
                            .with_context(context.clone()),
                        );
                    }
                    continue;
                };
                // Zero-pixel regions have a warning of their own.
                if pixels.is_empty() || target_pixels.is_empty() {
                    continue;
                }
                let holds = if field == "within" {
                    let inside = |axis: fn(&(i32, i32)) -> i32| {
                        let low = target_pixels.iter().map(axis).min();
                        let high = target_pixels.iter().map(axis).max();
                        pixels.iter().map(axis).all(|v| Some(v) >= low && Some(v) <= high)
                    };
                    inside(|p| p.0) && inside(|p| p.1)
                } else {
                    pixels.iter().any(|&(x, y)| {
                        (-1..=1)
                            .any(|dx| (-1..=1).any(|dy| target_pixels.contains(&(x + dx, y + dy))))
                    })
                };
                if !holds {
                    self.issues.push(
                        ValidationIssue::warning(
                            line_number,
                            IssueType::RangeValidation,
                            format!("Region {token} is not {field} {target}"),
                        )
                        .with_context(context.clone()),
                    );
                }
            }
        }
    }

    /// Validate a sprite definition
    fn validate_sprite(&mut self, line_number: usize, sprite: &crate::models::Sprite) {
        let name = &sprite.name;

        // Track as a local name
        self.local_names.insert(name.to_string());

        if sprite.extends.is_some() {
            self.extending_sprites.push((line_number, name.clone()));
        }

        if let (Some(points), Some([w, h])) =
            (sprite.metadata.as_ref().and_then(|m| m.points.as_ref()), sprite.size)
        {
            for (point, [x, y]) in points {
                if *x < 0 || *y < 0 || *x >= w as i32 || *y >= h as i32 {
                    self.issues.push(
                        ValidationIssue::warning(
                            line_number,
                            IssueType::OutOfCanvas,
                            format!(
                                "Attachment point {} at [{}, {}] is outside the {}x{} canvas",
                                point, x, y, w, h
                            ),
                        )
                        .with_context(format!("sprite \"{}\"", name)),
                    );
                }
            }
        }

        // Mark import as used if palette reference matches an imported name
        if let PaletteRef::Named(ref palette_name) = sprite.palette {
            self.mark_import_used(palette_name);
        }

        // Check for duplicate name
        if !self.sprite_names.insert(name.to_string()) {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::DuplicateName,
                    format!("Duplicate sprite name \"{}\"", name),
                )
                .with_context(format!("sprite \"{}\"", name)),
            );
        }

        // An omitted palette (empty Named ref) is legal with `extends` or
        // `source` — the base palette is inherited. On any other sprite it's a
        // missing-palette error. Skip token resolution in the inherited case so
        // we don't spuriously flag inherited tokens as undefined.
        let palette_omitted = matches!(&sprite.palette, PaletteRef::Named(n) if n.is_empty());
        if palette_omitted && sprite.extends.is_none() && sprite.source.is_none() {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::MissingPalette,
                    format!("Sprite \"{}\" has no palette", name),
                )
                .with_context(format!("sprite \"{}\"", name))
                .with_suggestion(
                    "add a `palette` reference, or use `extends`/`source` to inherit one"
                        .to_string(),
                ),
            );
        }

        // `remove` only means something alongside `extends`.
        if sprite.remove.is_some() && sprite.extends.is_none() {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::EmptyGrid,
                    format!(
                        "Sprite \"{}\" uses `remove` without `extends`; it has no effect",
                        name
                    ),
                )
                .with_context(format!("sprite \"{}\"", name)),
            );
        }

        // Get palette tokens for validation (skipped when inheriting a palette)
        let palette_tokens = if palette_omitted {
            None
        } else {
            self.get_palette_tokens(&sprite.palette, line_number, name)
        };

        // Validate sprites have regions defined (unless they inherit them from
        // another sprite via `source` or `extends`)
        if sprite.regions.is_none() && sprite.source.is_none() && sprite.extends.is_none() {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::EmptyGrid,
                    format!("Sprite \"{}\" has no regions defined", name),
                )
                .with_context(format!("sprite \"{}\"", name))
                .with_suggestion("add structured regions format to the sprite".to_string()),
            );
        }

        // Collect all tokens used in regions
        let mut all_tokens_used: HashSet<String> = HashSet::new();
        if let Some(regions) = &sprite.regions {
            for (region, def) in regions {
                all_tokens_used.insert(def.color_token(region).to_string());
            }
        }

        // Check for undefined tokens (only if we have palette info)
        if let Some(ref defined_tokens) = palette_tokens {
            for token in &all_tokens_used {
                if !defined_tokens.contains(token) {
                    let mut issue = ValidationIssue::warning(
                        line_number,
                        IssueType::UndefinedToken,
                        format!("Undefined token {}", token),
                    )
                    .with_context(format!("sprite \"{}\"", name));

                    // Try to suggest a correction
                    let known: Vec<&str> = defined_tokens.iter().map(|s| s.as_str()).collect();
                    if let Some(suggestion) = suggest_token(token, &known) {
                        issue = issue.with_suggestion(format!("did you mean {}?", suggestion));
                    }

                    self.issues.push(issue);
                }
            }
        }

        // Remember this sprite's (own named palette, extends target) so an
        // extending sprite that omits its palette can be resolved to the
        // inherited palette at end-of-file.
        let own_named_palette = match &sprite.palette {
            PaletteRef::Named(n) if !n.is_empty() => Some(n.clone()),
            _ => None,
        };
        self.sprite_palette_chain.insert(
            name.to_string(),
            (own_named_palette, sprite.extends.clone().or_else(|| sprite.source.clone())),
        );

        // Record token usage for end-of-file unused-token reporting (named
        // palettes are shared between sprites, so per-sprite reporting would
        // be noisy); inline palettes are self-contained — check immediately.
        match &sprite.palette {
            // Named palettes are checked after all source definitions exist.
            PaletteRef::Named(palette_name) => {
                if !palette_name.is_empty() {
                    self.used_palette_tokens.entry(palette_name.clone()).or_default();
                }
            }
            PaletteRef::Inline(colors) => {
                let mut unused: Vec<&String> =
                    colors.keys().filter(|t| *t != "_" && !all_tokens_used.contains(*t)).collect();
                unused.sort();
                if !unused.is_empty() {
                    self.issues.push(
                        ValidationIssue::warning(
                            line_number,
                            IssueType::UnusedToken,
                            format!(
                                "Palette tokens never used by any region: {} — often the mirror-image of a misspelled region key",
                                unused.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(", ")
                            ),
                        )
                        .with_context(format!("sprite \"{}\"", name)),
                    );
                }
            }
        }

        // Path syntax is invalid even when canvas dimensions are omitted.
        if let Some(regions) = &sprite.regions {
            let mut names: Vec<_> = regions.keys().collect();
            names.sort();
            for token in names {
                let mut stack = vec![&regions[token]];
                while let Some(region) = stack.pop() {
                    if let Some(error) = region.annular_error() {
                        self.issues.push(
                            ValidationIssue::error(
                                line_number,
                                IssueType::RangeValidation,
                                format!("Region {}: {}", token, error),
                            )
                            .with_context(format!("sprite \"{}\"", name)),
                        );
                    }
                    if let Some(path) = &region.path {
                        if let Err(error) = crate::path::parse_path(path) {
                            self.issues.push(
                                ValidationIssue::error(
                                    line_number,
                                    IssueType::InvalidPath,
                                    format!(
                                        "Region {} has invalid path: {}. Supported commands: M/m, L/l, H/h, V/v, C/c, S/s, Q/q, T/t, A/a, Z/z",
                                        token, error,
                                    ),
                                )
                                .with_context(format!("sprite \"{}\"", name)),
                            );
                        }
                    }
                    if let Some(source) = &region.inset {
                        if !regions.contains_key(source) {
                            self.issues.push(ValidationIssue::error(
                                line_number,
                                IssueType::UndefinedToken,
                                format!(
                                    "Region {} inset references unknown token '{}'",
                                    token, source
                                ),
                            ));
                        }
                        if !matches!(region.connectivity.unwrap_or(8), 4 | 8)
                            || region.to.is_some_and(|to| {
                                to < region
                                    .from
                                    .as_ref()
                                    .map_or(0, crate::models::RegionFrom::depth)
                            })
                        {
                            self.issues.push(ValidationIssue::error(
                                line_number,
                                IssueType::RangeValidation,
                                format!(
                                    "Region {} inset requires connectivity 4 or 8 and to >= from",
                                    token
                                ),
                            ));
                        }
                    }
                    stack.extend(region.base.as_deref());
                    for nested in
                        [&region.union, &region.subtract, &region.intersect].into_iter().flatten()
                    {
                        stack.extend(nested.iter());
                    }
                }
            }
        }

        // This does not need a size, which `extends` may inherit.
        if let Some(regions) = &sprite.regions {
            // Fields the renderer parses but does not apply, including those on
            // nested union/base/subtract/intersect regions.
            let mut region_names: Vec<&String> = regions.keys().collect();
            region_names.sort();
            for token in region_names {
                let mut stack = vec![&regions[token]];
                let mut ignored: Vec<String> = Vec::new();
                let mut unknown = std::collections::BTreeSet::new();
                while let Some(region) = stack.pop() {
                    for field in crate::structured::ignored_modifiers(region) {
                        if !ignored.contains(&field) {
                            ignored.push(field);
                        }
                    }
                    unknown.extend(region.unknown_fields.keys());
                    stack.extend(region.base.as_deref());
                    for nested in
                        [&region.union, &region.subtract, &region.intersect].into_iter().flatten()
                    {
                        stack.extend(nested.iter());
                    }
                }
                if !ignored.is_empty() {
                    self.issues.push(
                        ValidationIssue::warning(
                            line_number,
                            IssueType::IgnoredModifier,
                            format!(
                                "Region {} uses {} which {} not supported and {} ignored at render",
                                token,
                                ignored.join(", "),
                                if ignored.len() == 1 { "is" } else { "are" },
                                if ignored.len() == 1 { "is" } else { "are" },
                            ),
                        )
                        .with_context(format!("sprite \"{}\"", name)),
                    );
                }
                for field in unknown {
                    self.issues.push(
                        ValidationIssue::warning(
                            line_number,
                            IssueType::UnknownField,
                            format!(
                                "Region {} has unknown field \"{}\", which is ignored at render",
                                token, field
                            ),
                        )
                        .with_context(format!("sprite \"{}\"", name)),
                    );
                }
            }
        }

        // Rasterize the regions the way the renderer will (same two-pass
        // order for fill/auto-shadow references) and warn on what the
        // renderer would silently swallow: zero-pixel regions and pixels
        // clipped outside the canvas.
        if let (Some(regions), Some([w, h])) = (&sprite.regions, sprite.size) {
            let width = w as i32;
            let height = h as i32;
            // Honor a sprite-level group `translate` so off-canvas warnings
            // reflect what the renderer draws.
            let translated_owned;
            let regions = if let Some(group) = &sprite.translate {
                let mut cloned = regions.clone();
                crate::models::apply_group_translate(&mut cloned, group);
                translated_owned = cloned;
                &translated_owned
            } else {
                regions
            };
            // Region transforms that cannot be applied exactly are errors.
            for (token, message) in crate::structured::transform_string_errors(regions) {
                self.issues.push(
                    ValidationIssue::error(
                        line_number,
                        IssueType::InvalidTransform,
                        format!("Region {} has an invalid {}", token, message),
                    )
                    .with_context(format!("sprite \"{}\"", name)),
                );
            }
            // An extending sprite is checked once its base is known.
            if sprite.extends.is_none() {
                self.validate_region_references(line_number, name, regions);
            }
            if width > 0 && height > 0 {
                let mut raster_warnings = Vec::new();
                let rasterized = crate::structured::rasterize_regions(
                    regions,
                    width,
                    height,
                    &mut raster_warnings,
                );
                self.validate_region_constraints(line_number, sprite, regions, &rasterized);

                let mut tokens: Vec<&String> = rasterized.keys().collect();
                tokens.sort();
                // What a region makes of an inherited one is not known here.
                let inherited = if sprite.extends.is_some() {
                    regions_reading_others(regions)
                } else {
                    HashSet::new()
                };
                for token in tokens {
                    let pixels = &rasterized[token];
                    if pixels.is_empty() && inherited.contains(token.as_str()) {
                        continue;
                    }
                    if pixels.is_empty() {
                        let mut issue = ValidationIssue::warning(
                            line_number,
                            IssueType::EmptyRegion,
                            format!("Region {} resolves to zero pixels", token),
                        )
                        .with_context(format!("sprite \"{}\"", name));
                        if regions.get(token).is_some_and(|r| r.auto_outline.is_some()) {
                            issue = issue.with_suggestion(
                                "auto-outline produced no pixels; check that its source region exists and is non-empty".to_string(),
                            );
                        }
                        self.issues.push(issue);
                    } else {
                        let mut oob: Vec<&(i32, i32)> = pixels
                            .iter()
                            .filter(|(x, y)| *x < 0 || *y < 0 || *x >= width || *y >= height)
                            .collect();
                        if !oob.is_empty() {
                            oob.sort();
                            self.issues.push(
                                ValidationIssue::warning(
                                    line_number,
                                    IssueType::OutOfCanvas,
                                    format!(
                                        "Region {} has {} pixel(s) outside the {}x{} canvas (e.g. ({}, {})) — they are silently clipped at render",
                                        token,
                                        oob.len(),
                                        width,
                                        height,
                                        oob[0].0,
                                        oob[0].1
                                    ),
                                )
                                .with_context(format!("sprite \"{}\"", name)),
                            );
                        }
                    }
                }
            }
        }
    }

    /// Report `from` names that no region has, and regions that refer to each
    /// other in a circle. `regions` must include those of the base sprite.
    fn validate_region_references(
        &mut self,
        line_number: usize,
        sprite: &str,
        regions: &indexmap::IndexMap<String, crate::models::RegionDef>,
    ) {
        let context = format!("sprite \"{}\"", sprite);
        for (token, message) in crate::structured::from_errors(regions) {
            self.issues.push(
                ValidationIssue::error(
                    line_number,
                    IssueType::InvalidTransform,
                    format!("Region {} has an invalid {}", token, message),
                )
                .with_context(context.clone()),
            );
        }
        // The renderer draws a circle of other references and ignores one of them.
        let errors = crate::structured::from_cycles(regions);
        for cycle in crate::structured::region_cycles(regions) {
            if !errors.contains(&cycle) {
                let message = crate::structured::cycle_message(&cycle);
                self.issues.push(
                    ValidationIssue::warning(
                        line_number,
                        IssueType::CircularDependency,
                        format!("Region {}: {}", cycle[0], message),
                    )
                    .with_context(context.clone()),
                );
            }
        }
    }

    /// Check the references of extending sprites, now that every base is known.
    fn validate_inherited_references(&mut self) {
        for (line, name) in std::mem::take(&mut self.extending_sprites) {
            let resolved = self.token_sprites.resolve(&name, &self.token_palettes, false);
            if let Some(regions) = resolved.ok().and_then(|sprite| sprite.regions) {
                self.validate_region_references(line, &name, &regions);
            }
        }
    }

    /// Report palette tokens that no sprite in the file ever used. Called at
    /// the end of a file pass; only palettes referenced by at least one
    /// local sprite are checked, so palette-only library files stay quiet.
    pub fn report_unused_palette_tokens(&mut self) {
        // All definitions are present now, including forward-referenced bases.
        for (name, variant) in self.token_sprites.variants() {
            let line = self.variant_lines.get(name).copied().unwrap_or(0);
            if let Ok(base) = self.token_sprites.resolve(&variant.base, &self.token_palettes, false)
            {
                for (token, color) in &variant.palette {
                    if base.palette.contains_key(color) && parse_color(color).is_ok() {
                        self.issues.push(ValidationIssue::warning(line, IssueType::InvalidColor,
                            format!("Variant '{}' palette value '{}' is also a base palette token; use tokens: {{ {}: \"{}\" }} for token remapping", name, color, token, color)));
                    }
                }
                let mut effective = base.palette;
                effective.extend(variant.palette.clone());
                for (source, target) in &variant.tokens {
                    if !effective.contains_key(target) {
                        self.issues.push(ValidationIssue::error(
                            line,
                            IssueType::UndefinedToken,
                            format!(
                                "Variant '{}' token '{}' references unknown palette token '{}'",
                                name, source, target
                            ),
                        ));
                    }
                }
            }
        }
        // Resolve effective regions instead of counting only locally declared
        // keys. This also respects extends removal/patching and source chains.
        for name in self.sprite_palette_chain.keys() {
            let mut cursor = name.clone();
            let mut visited = HashSet::new();
            let palette_name = loop {
                if !visited.insert(cursor.clone()) {
                    break None;
                }
                match self.sprite_palette_chain.get(&cursor) {
                    Some((Some(palette_name), _)) => break Some(palette_name.clone()),
                    Some((None, Some(next))) => cursor = next.clone(),
                    _ => break None,
                }
            };
            let Some(palette_name) = palette_name else { continue };
            if let Ok(resolved) = self.token_sprites.resolve(name, &self.token_palettes, false) {
                let used = self.used_palette_tokens.entry(palette_name).or_default();
                if let Some(regions) = resolved.regions {
                    used.extend(
                        regions.iter().map(|(name, region)| region.color_token(name).to_string()),
                    );
                }
                // Targets of remaps consume palette entries even though region names stay stable.
                if let Some(sprite) = self.token_sprites.get_sprite(name) {
                    used.extend(sprite.tokens.values().cloned());
                }
                if let Some(variant) = self.token_sprites.get_variant(name) {
                    used.extend(variant.tokens.values().cloned());
                }
            }
        }

        let mut reports: Vec<(usize, String, Vec<String>)> = Vec::new();
        for (palette_name, used) in &self.used_palette_tokens {
            if let Some(defined) = self.palettes.get(palette_name) {
                let mut unused: Vec<String> =
                    defined.iter().filter(|t| *t != "_" && !used.contains(*t)).cloned().collect();
                unused.sort();
                if !unused.is_empty() {
                    let line = self.palette_lines.get(palette_name).copied().unwrap_or(0);
                    reports.push((line, palette_name.clone(), unused));
                }
            }
        }
        reports.sort();
        for (line, palette_name, unused) in reports {
            self.issues.push(
                ValidationIssue::warning(
                    line,
                    IssueType::UnusedToken,
                    format!(
                        "Palette tokens never used by any region: {} — often the mirror-image of a misspelled region key",
                        unused.join(", ")
                    ),
                )
                .with_context(format!("palette \"{}\"", palette_name)),
            );
        }
    }

    /// Get tokens defined in a palette reference
    fn get_palette_tokens(
        &mut self,
        palette_ref: &PaletteRef,
        line_number: usize,
        sprite_name: &str,
    ) -> Option<HashSet<String>> {
        match palette_ref {
            PaletteRef::Named(name) => {
                // Check for @include: syntax
                if name.starts_with("@include:") {
                    // Include files are not validated here
                    return None;
                }

                // Check for built-in palettes
                if self.builtin_palettes.contains(name) {
                    // Get tokens from built-in palette
                    let palette_name = name.strip_prefix('@').unwrap_or(name);
                    if let Some(palette) = crate::palettes::get_builtin(palette_name) {
                        return Some(palette.colors.keys().cloned().collect());
                    }
                    return None;
                }

                // Check if palette is defined
                if let Some(tokens) = self.palettes.get(name) {
                    return Some(tokens.clone());
                }

                // Palette not found
                self.issues.push(
                    ValidationIssue::warning(
                        line_number,
                        IssueType::MissingPalette,
                        format!("Palette \"{}\" not defined", name),
                    )
                    .with_context(format!("sprite \"{}\"", sprite_name)),
                );
                None
            }
            PaletteRef::Inline(colors) => {
                // Validate inline palette colors
                for (token, color) in colors {
                    if let Err(e) = parse_color(color) {
                        self.issues.push(
                            ValidationIssue::error(
                                line_number,
                                IssueType::InvalidColor,
                                format!("Invalid color \"{}\" for token {}: {}", color, token, e),
                            )
                            .with_context(format!("sprite \"{}\" inline palette", sprite_name)),
                        );
                    }
                }
                Some(colors.keys().cloned().collect())
            }
        }
    }

    /// Validate an animation definition
    fn validate_animation(&mut self, line_number: usize, name: &str) {
        // Check for duplicate name
        if !self.animation_names.insert(name.to_string()) {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::DuplicateName,
                    format!("Duplicate animation name \"{}\"", name),
                )
                .with_context(format!("animation \"{}\"", name)),
            );
        }
    }

    /// Validate a composition definition
    fn validate_composition(&mut self, line_number: usize, name: &str) {
        // Check for duplicate name
        if !self.composition_names.insert(name.to_string()) {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::DuplicateName,
                    format!("Duplicate composition name \"{}\"", name),
                )
                .with_context(format!("composition \"{}\"", name)),
            );
        }
    }

    /// Validate a variant definition
    fn validate_variant(
        &mut self,
        line_number: usize,
        name: &str,
        palette: &HashMap<String, String>,
    ) {
        // Check for duplicate name
        if !self.variant_names.insert(name.to_string()) {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::DuplicateName,
                    format!("Duplicate variant name \"{}\"", name),
                )
                .with_context(format!("variant \"{}\"", name)),
            );
        }

        // Validate palette override colors
        for (token, color) in palette {
            if let Err(e) = parse_color(color) {
                self.issues.push(
                    ValidationIssue::error(
                        line_number,
                        IssueType::InvalidColor,
                        format!("Invalid color \"{}\" for token {}: {}", color, token, e),
                    )
                    .with_context(format!("variant \"{}\"", name)),
                );
            }
        }
    }

    /// Validate a particle system definition
    fn validate_particle(&mut self, line_number: usize, particle: &Particle) {
        // Check for empty name
        if particle.name.is_empty() {
            self.issues.push(
                ValidationIssue::error(
                    line_number,
                    IssueType::DuplicateName, // Reusing for empty name validation
                    "Particle system has empty name".to_string(),
                )
                .with_context("particle".to_string()),
            );
        }

        // Check for empty sprite reference
        if particle.sprite.is_empty() {
            self.issues.push(
                ValidationIssue::error(
                    line_number,
                    IssueType::MissingPalette, // Reusing for missing sprite reference
                    "Particle system has empty sprite reference".to_string(),
                )
                .with_context(format!("particle \"{}\"", particle.name)),
            );
        }

        // Validate emitter lifetime range
        if particle.emitter.lifetime[0] > particle.emitter.lifetime[1] {
            self.issues.push(
                ValidationIssue::warning(
                    line_number,
                    IssueType::RangeValidation,
                    format!(
                        "Particle lifetime min ({}) > max ({})",
                        particle.emitter.lifetime[0], particle.emitter.lifetime[1]
                    ),
                )
                .with_context(format!("particle \"{}\"", particle.name)),
            );
        }
    }

    /// Mark an import as used if a referenced name matches an imported item.
    fn mark_import_used(&mut self, name: &str) {
        // Check if the name or its prefix matches any tracked import
        let base_name = name.split(':').next().unwrap_or(name);
        for tracked in &mut self.tracked_imports {
            // Check alias match (e.g., "hero" in "hero:idle")
            if let Some(ref alias) = tracked.import.alias {
                if base_name == alias {
                    tracked.used = true;
                    return;
                }
            }

            // Check selective import match
            if let Some(ref palettes) = tracked.import.palettes {
                if palettes.iter().any(|p| p == name) {
                    tracked.used = true;
                    return;
                }
            }
            if let Some(ref sprites) = tracked.import.sprites {
                if sprites.iter().any(|s| s == name) {
                    tracked.used = true;
                    return;
                }
            }
            if let Some(ref transforms) = tracked.import.transforms {
                if transforms.iter().any(|t| t == name) {
                    tracked.used = true;
                    return;
                }
            }
            if let Some(ref animations) = tracked.import.animations {
                if animations.iter().any(|a| a == name) {
                    tracked.used = true;
                    return;
                }
            }

            // For unfiltered imports, mark used if the from path basename matches
            if !tracked.import.is_selective() && tracked.import.alias.is_none() {
                // Unfiltered import — all items are available by short name.
                // We can't know which items the file provides without resolving,
                // so mark as used on any reference that isn't locally defined.
                if !self.palette_names.contains(name) && !self.sprite_names.contains(name) {
                    tracked.used = true;
                    return;
                }
            }
        }
    }

    /// Validate import declarations against a project registry.
    ///
    /// Checks that:
    /// - Import target files/items can be resolved
    /// - Reports unused imports
    pub fn validate_imports_with_project(&mut self, file_path: &Path, src_root: &Path) {
        use crate::resolve_imports::ImportResolver;

        let base_dir = file_path.parent().unwrap_or(Path::new("."));

        for tracked in &self.tracked_imports {
            let import = &tracked.import;
            let mut resolver = ImportResolver::new(Some(src_root.to_path_buf()), false);
            resolver.mark_visited(file_path);

            let local_names_clone = self.local_names.clone();
            match resolver.resolve_all(std::slice::from_ref(import), base_dir, &local_names_clone) {
                Ok(_resolved) => {
                    // Import resolved successfully
                }
                Err(e) => {
                    self.issues.push(
                        ValidationIssue::error(
                            tracked.line,
                            IssueType::UnresolvedImport,
                            format!("Cannot resolve import: {}", e),
                        )
                        .with_context(format!("import from \"{}\"", import.from)),
                    );
                }
            }
        }

        // Report unused imports
        // We need to clone to avoid borrow issues
        let unused: Vec<(usize, String)> = self
            .tracked_imports
            .iter()
            .filter(|t| !t.used)
            .map(|t| (t.line, t.import.from.clone()))
            .collect();

        for (line, from) in unused {
            self.issues.push(
                ValidationIssue::warning(
                    line,
                    IssueType::UnusedImport,
                    format!("Import from \"{}\" is never used", from),
                )
                .with_context(format!("import from \"{}\"", from)),
            );
        }
    }

    /// Validate a file
    ///
    /// Supports both single-line JSONL and multi-line JSON5 formats.
    pub fn validate_file(&mut self, path: &Path) -> Result<()> {
        let file = File::open(path)?;
        let reader = BufReader::new(file);

        let mut accumulator = String::new();
        let mut start_line = 1;
        let mut current_line = 0;
        let mut brace_depth = 0;
        let mut bracket_depth = 0;
        let mut in_string = false;
        let mut escape_next = false;
        #[allow(unused_assignments)]
        let mut in_single_line_comment = false;
        let mut in_multi_line_comment = false;
        let mut prev_char: Option<char> = None;

        for line_result in reader.lines() {
            current_line += 1;

            let line = match line_result {
                Ok(l) => l,
                Err(e) => {
                    self.issues.push(ValidationIssue::error(
                        current_line,
                        IssueType::JsonSyntax,
                        format!("IO error reading line: {}", e),
                    ));
                    continue;
                }
            };

            // Reset single-line comment flag at start of new line
            in_single_line_comment = false;

            // Skip empty lines when not accumulating
            if accumulator.is_empty() && line.trim().is_empty() {
                continue;
            }

            // Skip standalone comment lines when not accumulating
            if accumulator.is_empty() {
                let trimmed = line.trim();
                if trimmed.starts_with("//") || trimmed.starts_with("/*") {
                    continue;
                }
            }

            // Start tracking from this line if accumulator was empty
            if accumulator.is_empty() {
                start_line = current_line;
            }

            // Add line to accumulator
            if !accumulator.is_empty() {
                accumulator.push('\n');
            }
            accumulator.push_str(&line);

            // Track brace/bracket depth to detect complete objects
            for ch in line.chars() {
                // Handle multi-line comment end
                if in_multi_line_comment {
                    if prev_char == Some('*') && ch == '/' {
                        in_multi_line_comment = false;
                    }
                    prev_char = Some(ch);
                    continue;
                }

                // Check for comment starts
                if !in_string && !in_single_line_comment {
                    if prev_char == Some('/') && ch == '/' {
                        in_single_line_comment = true;
                        prev_char = Some(ch);
                        continue;
                    }
                    if prev_char == Some('/') && ch == '*' {
                        in_multi_line_comment = true;
                        prev_char = Some(ch);
                        continue;
                    }
                }

                prev_char = Some(ch);

                // Skip if in comment
                if in_single_line_comment {
                    continue;
                }

                if escape_next {
                    escape_next = false;
                    continue;
                }

                match ch {
                    '\\' if in_string => escape_next = true,
                    '"' if !in_string => in_string = true,
                    '"' if in_string => in_string = false,
                    '{' if !in_string => brace_depth += 1,
                    '}' if !in_string => brace_depth -= 1,
                    '[' if !in_string => bracket_depth += 1,
                    ']' if !in_string => bracket_depth -= 1,
                    _ => {}
                }
            }

            // Reset prev_char at end of line (for comment detection across lines)
            prev_char = None;

            // Try to validate when braces are balanced
            if brace_depth == 0 && bracket_depth == 0 && !accumulator.trim().is_empty() {
                self.validate_line(start_line, &accumulator);

                accumulator.clear();
                in_string = false;
                escape_next = false;
                // in_single_line_comment is reset at line start (line 766)
            }
        }

        // Handle any remaining accumulated content
        if !accumulator.trim().is_empty() {
            self.validate_line(start_line, &accumulator);
        }

        self.validate_inherited_references();
        self.report_unused_palette_tokens();

        Ok(())
    }

    /// Get all collected issues
    pub fn issues(&self) -> &[ValidationIssue] {
        &self.issues
    }

    /// Consume the validator and return all issues
    pub fn into_issues(self) -> Vec<ValidationIssue> {
        self.issues
    }

    /// Check if there are any errors
    pub fn has_errors(&self) -> bool {
        self.issues.iter().any(|i| matches!(i.severity, Severity::Error))
    }

    /// Check if there are any warnings
    pub fn has_warnings(&self) -> bool {
        self.issues.iter().any(|i| matches!(i.severity, Severity::Warning))
    }

    /// Count errors
    pub fn error_count(&self) -> usize {
        self.issues.iter().filter(|i| matches!(i.severity, Severity::Error)).count()
    }

    /// Count warnings
    pub fn warning_count(&self) -> usize {
        self.issues.iter().filter(|i| matches!(i.severity, Severity::Warning)).count()
    }
}

/// Suggest a similar token using Levenshtein distance
pub fn suggest_token(unknown: &str, known: &[&str]) -> Option<String> {
    // Only consider tokens with distance <= 2
    const MAX_DISTANCE: usize = 2;

    let mut best_match: Option<(&str, usize)> = None;

    for candidate in known {
        let distance = levenshtein_distance(unknown, candidate);
        if distance <= MAX_DISTANCE {
            match best_match {
                None => best_match = Some((candidate, distance)),
                Some((_, best_dist)) if distance < best_dist => {
                    best_match = Some((candidate, distance))
                }
                _ => {}
            }
        }
    }

    best_match.map(|(s, _)| s.to_string())
}

/// Calculate Levenshtein distance between two strings
fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let a_len = a_chars.len();
    let b_len = b_chars.len();

    // Quick checks
    if a_len == 0 {
        return b_len;
    }
    if b_len == 0 {
        return a_len;
    }

    // DP table
    let mut dp = vec![vec![0usize; b_len + 1]; a_len + 1];

    // Initialize base cases
    for i in 0..=a_len {
        dp[i][0] = i;
    }
    for j in 0..=b_len {
        dp[0][j] = j;
    }

    // Fill table
    for i in 1..=a_len {
        for j in 1..=b_len {
            let cost = if a_chars[i - 1] == b_chars[j - 1] { 0 } else { 1 };
            dp[i][j] = (dp[i - 1][j] + 1) // deletion
                .min(dp[i][j - 1] + 1) // insertion
                .min(dp[i - 1][j - 1] + cost); // substitution
        }
    }

    dp[a_len][b_len]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    fn test_levenshtein_identical() {
        assert_eq!(levenshtein_distance("test", "test"), 0);
        assert_eq!(levenshtein_distance("{skin}", "{skin}"), 0);
    }

    #[test]
    fn test_levenshtein_one_char_diff() {
        assert_eq!(levenshtein_distance("{skni}", "{skin}"), 2); // transposition = 2 ops
        assert_eq!(levenshtein_distance("{hiar}", "{hair}"), 2); // transposition = 2 ops
        assert_eq!(levenshtein_distance("{skinx}", "{skin}"), 1); // deletion
        assert_eq!(levenshtein_distance("{skin}", "{skinx}"), 1); // insertion
    }

    #[test]
    fn test_levenshtein_distant() {
        assert!(levenshtein_distance("{xyz}", "{abc}") > 2);
        assert!(levenshtein_distance("{completely}", "{different}") > 2);
    }

    #[test]
    fn test_suggest_token_typo() {
        let known = vec!["{skin}", "{hair}", "{outline}"];
        assert_eq!(suggest_token("{skni}", &known), Some("{skin}".to_string()));
        assert_eq!(suggest_token("{hiar}", &known), Some("{hair}".to_string()));
    }

    #[test]
    fn test_suggest_token_no_match() {
        let known = vec!["{skin}", "{hair}"];
        assert_eq!(suggest_token("{xyz123456}", &known), None);
    }

    #[test]
    fn test_validate_valid_json() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000"}}"##,
        );
        assert!(validator.issues().is_empty());
    }

    #[test]
    fn test_validate_invalid_json() {
        let mut validator = Validator::new();
        validator.validate_line(1, "{not valid json}");
        assert_eq!(validator.issues().len(), 1);
        assert_eq!(validator.issues()[0].issue_type, IssueType::JsonSyntax);
        assert!(validator.has_errors());
    }

    #[test]
    fn test_validate_missing_type() {
        let mut validator = Validator::new();
        validator.validate_line(1, r#"{"name": "test"}"#);
        assert_eq!(validator.issues().len(), 1);
        assert_eq!(validator.issues()[0].issue_type, IssueType::MissingType);
    }

    #[test]
    fn test_validate_unknown_type() {
        let mut validator = Validator::new();
        validator.validate_line(1, r#"{"type": "unknown", "name": "test"}"#);
        assert_eq!(validator.issues().len(), 1);
        assert_eq!(validator.issues()[0].issue_type, IssueType::UnknownType);
        assert!(validator.has_warnings());
    }

    #[test]
    fn test_validate_invalid_color() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#GGG"}}"##,
        );
        assert_eq!(validator.issues().len(), 1);
        assert_eq!(validator.issues()[0].issue_type, IssueType::InvalidColor);
    }

    #[test]
    fn test_validate_no_regions() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000"}}"##,
        );
        validator.validate_line(2, r#"{"type": "sprite", "name": "test", "palette": "test"}"#);

        let empty_issues: Vec<_> =
            validator.issues().iter().filter(|i| i.issue_type == IssueType::EmptyGrid).collect();
        assert_eq!(empty_issues.len(), 1);
    }

    #[test]
    fn test_validate_undefined_token() {
        let mut validator = Validator::new();
        // First define a palette
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"a": "#FF0000"}}"##,
        );
        // Then a sprite using undefined token (b is not in palette)
        validator.validate_line(
            2,
            r#"{"type": "sprite", "name": "test", "size": [4, 4], "palette": "test", "regions": {"b": {"rect": [0, 0, 4, 4]}}}"#,
        );
        assert_eq!(validator.issues().len(), 1);
        assert_eq!(validator.issues()[0].issue_type, IssueType::UndefinedToken);
        assert_eq!(validator.issues()[0].line, 2);
    }

    #[test]
    fn test_validate_duplicate_name() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000"}}"##,
        );
        validator.validate_line(
            2,
            r##"{"type": "palette", "name": "test", "colors": {"{b}": "#00FF00"}}"##,
        );

        let duplicate_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::DuplicateName)
            .collect();
        assert_eq!(duplicate_issues.len(), 1);
    }

    #[test]
    fn test_validate_missing_palette() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r#"{"type": "sprite", "name": "test", "size": [4, 4], "palette": "nonexistent", "regions": {"a": {"rect": [0, 0, 4, 4]}}}"#,
        );

        let missing_palette_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::MissingPalette)
            .collect();
        assert_eq!(missing_palette_issues.len(), 1);
    }

    #[test]
    fn test_validate_omitted_palette_without_extends_warns() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r#"{"type": "sprite", "name": "test", "size": [4, 4], "regions": {"a": {"rect": [0, 0, 4, 4]}}}"#,
        );
        let missing: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::MissingPalette)
            .collect();
        assert_eq!(missing.len(), 1);
    }

    #[test]
    fn test_extends_token_usage_credits_inherited_palette() {
        // A token used only by a palette-omitting `extends` frame must not be
        // reported as unused on the inherited named palette.
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "p", "colors": {"_": "transparent", "ring": "#888888", "spark": "#FFD700"}}"##,
        );
        validator.validate_line(
            2,
            r##"{"type": "sprite", "name": "base", "size": [8, 8], "palette": "p", "regions": {"ring": {"rect": [1, 5, 6, 2]}}}"##,
        );
        // Only this extending frame (which omits its palette) uses `spark`.
        validator.validate_line(
            3,
            r##"{"type": "sprite", "name": "frame", "extends": "base", "regions": {"spark": {"points": [[2, 2]]}}}"##,
        );
        validator.report_unused_palette_tokens();
        assert!(
            !validator.issues().iter().any(|i| matches!(i.issue_type, IssueType::UnusedToken)),
            "spark is used by an extending frame; must not be flagged unused: {:?}",
            validator.issues()
        );
    }

    #[test]
    fn test_validate_omitted_palette_with_extends_ok() {
        // An `extends` sprite may omit its palette — it inherits the base's.
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r#"{"type": "sprite", "name": "frame_b", "extends": "frame_a", "regions": {"flame": {"rect": [0, 0, 2, 2]}}}"#,
        );
        let missing: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::MissingPalette)
            .collect();
        assert!(missing.is_empty(), "extends sprite should not warn on omitted palette");
    }

    #[test]
    fn test_validate_inline_palette() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "sprite", "name": "test", "size": [4, 4], "palette": {"a": "#FF0000"}, "regions": {"a": {"rect": [0, 0, 4, 4]}}}"##,
        );
        assert!(validator.issues().is_empty());
    }

    #[test]
    fn test_validate_inline_palette_invalid_color() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "sprite", "name": "test", "size": [4, 4], "palette": {"a": "#INVALID"}, "regions": {"a": {"rect": [0, 0, 4, 4]}}}"##,
        );
        assert_eq!(validator.issues().len(), 1);
        assert_eq!(validator.issues()[0].issue_type, IssueType::InvalidColor);
    }

    #[test]
    #[serial]
    fn test_validate_palette_with_var_in_color_mix() {
        // TTP-hm34: var() inside color-mix() should work
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"--skin": "#d8b088", "skin": "var(--skin)", "skin_hi": "color-mix(in oklch, var(--skin) 40%, white)"}}"##,
        );
        // Should have no errors - var() references should be resolved before parsing
        let errors: Vec<_> =
            validator.issues().iter().filter(|i| i.severity == Severity::Error).collect();
        assert!(
            errors.is_empty(),
            "Expected no errors for var() in color-mix(), got: {:?}",
            errors
        );
    }

    #[test]
    #[serial]
    fn test_validate_palette_with_undefined_var() {
        // Undefined var() should produce a warning, not crash
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"bad": "var(--undefined)"}}"##,
        );
        // Should have a warning about the undefined variable
        let warnings: Vec<_> =
            validator.issues().iter().filter(|i| i.severity == Severity::Warning).collect();
        assert!(!warnings.is_empty(), "Expected warning for undefined var()");
    }

    #[test]
    #[serial]
    #[ignore = "Grid format deprecated"]
    fn test_validate_file_errors() {
        use std::path::Path;

        let fixture_path = Path::new("tests/fixtures/invalid/validate_errors.jsonl");
        if !fixture_path.exists() {
            return; // Skip if fixture not available
        }

        let mut validator = Validator::new();
        validator.validate_file(fixture_path).unwrap();

        // Should have warnings for undefined tokens
        let undefined_token_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::UndefinedToken)
            .collect();
        assert!(!undefined_token_issues.is_empty(), "Expected undefined token warning");
    }

    #[test]
    #[serial]
    #[ignore = "Grid format deprecated"]
    fn test_validate_file_typos() {
        use std::path::Path;

        let fixture_path = Path::new("tests/fixtures/invalid/validate_typo.jsonl");
        if !fixture_path.exists() {
            return; // Skip if fixture not available
        }

        let mut validator = Validator::new();
        validator.validate_file(fixture_path).unwrap();

        // Should have warnings for undefined tokens with suggestions
        let undefined_token_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::UndefinedToken)
            .collect();

        // Should find {skni} and {hiar} as undefined
        assert_eq!(undefined_token_issues.len(), 2, "Expected 2 undefined token warnings");

        // Check that suggestions are provided
        let has_skin_suggestion = undefined_token_issues
            .iter()
            .any(|i| i.suggestion.as_ref().is_some_and(|s| s.contains("{skin}")));
        let has_hair_suggestion = undefined_token_issues
            .iter()
            .any(|i| i.suggestion.as_ref().is_some_and(|s| s.contains("{hair}")));

        assert!(has_skin_suggestion, "Expected suggestion for {{skin}}");
        assert!(has_hair_suggestion, "Expected suggestion for {{hair}}");
    }

    #[test]
    fn test_validate_palette_with_valid_roles() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000", "{b}": "#00FF00"}, "roles": {"{a}": "boundary", "{b}": "fill"}}"##,
        );
        assert!(validator.issues().is_empty(), "Valid roles should not produce issues");
    }

    #[test]
    fn test_validate_palette_with_invalid_role_token() {
        let mut validator = Validator::new();
        // Role references {c} which is not defined in colors
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000"}, "roles": {"{c}": "boundary"}}"##,
        );

        let invalid_role_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::InvalidRoleToken)
            .collect();
        assert_eq!(invalid_role_issues.len(), 1);
        assert!(invalid_role_issues[0].message.contains("{c}"));
        assert!(invalid_role_issues[0].message.contains("boundary"));
    }

    #[test]
    fn test_validate_palette_with_multiple_invalid_role_tokens() {
        let mut validator = Validator::new();
        // Roles reference {b} and {c} which are not defined in colors
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000"}, "roles": {"{b}": "shadow", "{c}": "highlight"}}"##,
        );

        let invalid_role_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::InvalidRoleToken)
            .collect();
        assert_eq!(invalid_role_issues.len(), 2);
    }

    #[test]
    fn test_validate_palette_with_all_role_types() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000", "{b}": "#00FF00", "{c}": "#0000FF", "{d}": "#FFFF00", "{e}": "#FF00FF"}, "roles": {"{a}": "boundary", "{b}": "anchor", "{c}": "fill", "{d}": "shadow", "{e}": "highlight"}}"##,
        );
        assert!(validator.issues().is_empty(), "All valid role types should be accepted");
    }

    #[test]
    fn test_validate_relationship_valid() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{base}": "#FF0000", "{shadow}": "#AA0000"}, "relationships": {"{shadow}": {"type": "derives-from", "target": "{base}"}}}"##,
        );
        assert!(validator.issues().is_empty(), "Expected no issues for valid relationship");
    }

    #[test]
    fn test_validate_relationship_invalid_source() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{base}": "#FF0000"}, "relationships": {"{undefined}": {"type": "derives-from", "target": "{base}"}}}"##,
        );
        let issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::InvalidRelationshipTarget)
            .collect();
        assert_eq!(issues.len(), 1, "Expected 1 invalid relationship target issue");
        assert!(issues[0].message.contains("{undefined}"));
    }

    #[test]
    fn test_validate_relationship_invalid_target() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{shadow}": "#AA0000"}, "relationships": {"{shadow}": {"type": "derives-from", "target": "{undefined}"}}}"##,
        );
        let issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::InvalidRelationshipTarget)
            .collect();
        assert_eq!(issues.len(), 1, "Expected 1 invalid relationship target issue");
        assert!(issues[0].message.contains("{undefined}"));
    }

    #[test]
    fn test_validate_relationship_circular_dependency() {
        let mut validator = Validator::new();
        // Create a cycle: a -> b -> c -> a
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000", "{b}": "#00FF00", "{c}": "#0000FF"}, "relationships": {"{a}": {"type": "derives-from", "target": "{b}"}, "{b}": {"type": "derives-from", "target": "{c}"}, "{c}": {"type": "derives-from", "target": "{a}"}}}"##,
        );
        let issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::CircularDependency)
            .collect();
        assert!(!issues.is_empty(), "Expected circular dependency issue");
    }

    #[test]
    fn test_validate_relationship_types() {
        let mut validator = Validator::new();
        // Test all relationship types
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000", "{b}": "#00FF00", "{c}": "#0000FF", "{d}": "#FFFF00", "{e}": "#FF00FF"}, "relationships": {"{a}": {"type": "derives-from", "target": "{b}"}, "{b}": {"type": "contained-within", "target": "{c}"}, "{c}": {"type": "adjacent-to", "target": "{d}"}, "{d}": {"type": "paired-with", "target": "{e}"}}}"##,
        );
        assert!(validator.issues().is_empty(), "Expected no issues for valid relationship types");
    }

    #[test]
    fn test_validate_relationship_invalid_type() {
        let mut validator = Validator::new();
        // Invalid relationship type should fail JSON parsing
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000", "{b}": "#00FF00"}, "relationships": {"{a}": {"type": "invalid-type", "target": "{b}"}}}"##,
        );
        // This should result in a JSON syntax error because the enum doesn't include "invalid-type"
        let issues: Vec<_> =
            validator.issues().iter().filter(|i| i.issue_type == IssueType::JsonSyntax).collect();
        assert_eq!(issues.len(), 1, "Expected JSON syntax error for invalid relationship type");
    }

    #[test]
    fn test_validate_import_shadowed_alias() {
        let mut validator = Validator::new();
        // Define a local palette first
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "colors", "colors": {"{a}": "#FF0000"}}"##,
        );
        // Import with alias that matches the local name
        validator.validate_line(2, r#"{"type": "import", "from": "./other", "as": "colors"}"#);

        let shadowed_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::ShadowedImport)
            .collect();
        assert_eq!(shadowed_issues.len(), 1, "Expected 1 shadowed import issue");
        assert!(shadowed_issues[0].message.contains("colors"));
    }

    #[test]
    fn test_validate_import_no_shadow_when_no_conflict() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "colors", "colors": {"{a}": "#FF0000"}}"##,
        );
        // Import with alias that doesn't conflict
        validator.validate_line(2, r#"{"type": "import", "from": "./other", "as": "external"}"#);

        let shadowed_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::ShadowedImport)
            .collect();
        assert!(shadowed_issues.is_empty(), "Expected no shadowed import issues");
    }

    #[test]
    fn test_validate_unused_import_detection() {
        let mut validator = Validator::new();
        // Import that is never referenced
        validator.validate_line(
            1,
            r#"{"type": "import", "from": "./palettes", "palettes": ["unused_pal"]}"#,
        );
        // A sprite that doesn't use the imported palette
        validator.validate_line(
            2,
            r##"{"type": "palette", "name": "local", "colors": {"{a}": "#FF0000"}}"##,
        );
        validator.validate_line(
            3,
            r#"{"type": "sprite", "name": "test", "size": [4, 4], "palette": "local", "regions": {"a": {"rect": [0, 0, 4, 4]}}}"#,
        );

        // Run import validation (without project context, just check unused detection)
        // The unused imports should be reported via validate_imports_with_project,
        // but we can check that the tracking mechanism works
        let unused: Vec<_> = validator.tracked_imports.iter().filter(|t| !t.used).collect();
        assert_eq!(unused.len(), 1, "Expected 1 unused import");
        assert_eq!(unused[0].import.from, "./palettes");
    }

    #[test]
    fn test_duplicate_region_key_detected() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "sprite", "name": "dup", "size": [16, 16], "palette": {"_": "transparent", "b": "#FF0000"},
                "regions": { b: { rect: [0, 0, 4, 4] }, b: { rect: [10, 10, 4, 4] } }}"##,
        );
        assert!(
            validator
                .issues()
                .iter()
                .any(|i| matches!(i.issue_type, IssueType::DuplicateRegionKey)),
            "duplicate region key must be reported: {:?}",
            validator.issues()
        );
    }

    #[test]
    fn test_duplicate_region_keys_nested_objects_not_confused() {
        let mut validator = Validator::new();
        // Same key names inside DIFFERENT region values (e.g. union members)
        // and in non-region nested objects must not count as duplicates.
        validator.validate_line(
            1,
            r##"{"type": "sprite", "name": "ok", "size": [16, 16], "palette": {"_": "transparent", "a": "#FF0000", "b": "#00FF00"},
                "regions": {"a": {"union": [{"rect": [0, 0, 2, 2]}, {"rect": [4, 4, 2, 2]}]}, "b": {"points": [[1, 1]]}}}"##,
        );
        assert!(
            !validator
                .issues()
                .iter()
                .any(|i| matches!(i.issue_type, IssueType::DuplicateRegionKey)),
            "no duplicates here: {:?}",
            validator.issues()
        );
    }

    #[test]
    fn test_out_of_canvas_pixels_warned() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "sprite", "name": "oob", "size": [16, 16], "palette": {"_": "transparent", "c": "#FF0000"},
                "regions": {"c": {"points": [[30, 30], [2, 2]]}}}"##,
        );
        assert!(
            validator.issues().iter().any(|i| matches!(i.issue_type, IssueType::OutOfCanvas)),
            "out-of-canvas pixel must be reported: {:?}",
            validator.issues()
        );
    }

    #[test]
    fn test_empty_region_warned() {
        let mut validator = Validator::new();
        // An empty point list is a canonical zero-pixel region.
        validator.validate_line(
            1,
            r##"{"type": "sprite", "name": "hollow", "size": [16, 16], "palette": {"_": "transparent", "b": "#FF0000", "d": "#000000"},
                "regions": {"b": {"rect": [5, 5, 6, 6]}, "d": {"points": []}}}"##,
        );
        assert!(
            validator.issues().iter().any(|i| matches!(i.issue_type, IssueType::EmptyRegion)),
            "zero-pixel region must be reported: {:?}",
            validator.issues()
        );
    }

    #[test]
    fn test_auto_outline_renders_and_does_not_warn() {
        let mut validator = Validator::new();
        // auto-outline now emits a real silhouette band, so it must NOT be
        // flagged as a zero-pixel region when its source exists.
        validator.validate_line(
            1,
            r##"{"type": "sprite", "name": "blob", "size": [16, 16], "palette": {"_": "transparent", "b": "#FF0000", "d": "#000000"},
                "regions": {"b": {"rect": [5, 5, 6, 6], "z": 1}, "d": {"auto-outline": "b", "z": 0}}}"##,
        );
        assert!(
            !validator.issues().iter().any(|i| matches!(i.issue_type, IssueType::EmptyRegion)),
            "auto-outline should render pixels now: {:?}",
            validator.issues()
        );
    }

    #[test]
    fn test_unused_inline_palette_token_warned() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "sprite", "name": "s", "size": [4, 4], "palette": {"_": "transparent", "a": "#FF0000", "ghost": "#00FF00"},
                "regions": {"a": {"rect": [0, 0, 4, 4]}}}"##,
        );
        assert!(
            validator.issues().iter().any(|i| matches!(i.issue_type, IssueType::UnusedToken)),
            "unused inline palette token must be reported: {:?}",
            validator.issues()
        );
    }

    #[test]
    fn test_unused_named_palette_token_reported_at_file_end() {
        let mut validator = Validator::new();
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "p", "colors": {"_": "transparent", "a": "#FF0000", "ghost": "#00FF00"}}"##,
        );
        validator.validate_line(
            2,
            r##"{"type": "sprite", "name": "s", "size": [4, 4], "palette": "p", "regions": {"a": {"rect": [0, 0, 4, 4]}}}"##,
        );
        validator.report_unused_palette_tokens();
        let unused: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| matches!(i.issue_type, IssueType::UnusedToken))
            .collect();
        assert_eq!(unused.len(), 1, "exactly the ghost token: {:?}", validator.issues());
        assert!(unused[0].message.contains("ghost"));
    }

    #[test]
    fn test_palette_only_file_stays_quiet() {
        let mut validator = Validator::new();
        // A palette library file: no local sprites use it — unused-token
        // reporting must not fire (sprites in other files may use it).
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "lib", "colors": {"_": "transparent", "a": "#FF0000"}}"##,
        );
        validator.report_unused_palette_tokens();
        assert!(
            !validator.issues().iter().any(|i| matches!(i.issue_type, IssueType::UnusedToken)),
            "palette-only files must stay quiet: {:?}",
            validator.issues()
        );
    }

    #[test]
    fn test_validate_used_import_tracked() {
        let mut validator = Validator::new();
        // Import a palette
        validator
            .validate_line(1, r#"{"type": "import", "from": "./shared", "palettes": ["gameboy"]}"#);
        // Use the imported palette in a sprite
        validator.validate_line(
            2,
            r#"{"type": "sprite", "name": "hero", "size": [4, 4], "palette": "gameboy", "regions": {"a": {"rect": [0, 0, 4, 4]}}}"#,
        );

        let used: Vec<_> = validator.tracked_imports.iter().filter(|t| t.used).collect();
        assert_eq!(used.len(), 1, "Expected 1 used import");
    }

    #[test]
    fn test_validate_used_import_by_alias() {
        let mut validator = Validator::new();
        // Import with alias
        validator.validate_line(1, r#"{"type": "import", "from": "./shared", "as": "shared"}"#);
        // Use the alias in a sprite palette reference
        validator.validate_line(
            2,
            r#"{"type": "sprite", "name": "hero", "size": [4, 4], "palette": "shared:gameboy", "regions": {"a": {"rect": [0, 0, 4, 4]}}}"#,
        );

        let used: Vec<_> = validator.tracked_imports.iter().filter(|t| t.used).collect();
        assert_eq!(used.len(), 1, "Expected 1 used import (alias match)");
    }

    #[test]
    fn test_validate_relationship_no_cycle_in_chain() {
        let mut validator = Validator::new();
        // Linear chain without cycle: a -> b -> c (no cycle)
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000", "{b}": "#00FF00", "{c}": "#0000FF"}, "relationships": {"{a}": {"type": "derives-from", "target": "{b}"}, "{b}": {"type": "derives-from", "target": "{c}"}}}"##,
        );
        let cycle_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::CircularDependency)
            .collect();
        assert!(cycle_issues.is_empty(), "Expected no circular dependency issues for linear chain");
    }

    #[test]
    fn test_validate_relationship_self_reference() {
        let mut validator = Validator::new();
        // Self-reference: a -> a (single node cycle)
        validator.validate_line(
            1,
            r##"{"type": "palette", "name": "test", "colors": {"{a}": "#FF0000"}, "relationships": {"{a}": {"type": "derives-from", "target": "{a}"}}}"##,
        );
        let cycle_issues: Vec<_> = validator
            .issues()
            .iter()
            .filter(|i| i.issue_type == IssueType::CircularDependency)
            .collect();
        assert!(!cycle_issues.is_empty(), "Expected circular dependency issue for self-reference");
    }
}
