//! #96 (M6-13) smart collections: a named, saved search. Membership is never stored; it is
//! evaluated when the collection is listed (`LibraryFilter::smart_collection`), through the
//! same search compilation as the Search tab (`search::service::matching_papers`) plus the
//! library filter predicates for the conditions the DSL cannot say.
//!
//! The definition is versioned (`SMART_QUERY_VERSION`). The DSL part is stored in its
//! canonical form (`search::query::canonical`); chip conditions are stored by ID (tags,
//! collections), never by a name that can be reassigned. A stored definition that does not
//! validate any more (unknown version, unparsable text) is reported with `error` and lists
//! nothing: it is never widened to "every paper".
use crate::{
    ServiceError,
    search::{query, service::MatchScope, types::SourceSet},
};
use cm_domain::{CollectionId, SmartCollectionId, TagId, organization_name};
use serde::{Deserialize, Serialize};

/// Version of `SmartQuery`'s meaning (DSL grammar, chip fields, evaluation rules).
pub const SMART_QUERY_VERSION: u32 = 1;
/// Tags or collections one definition may name.
pub const MAX_SMART_IDS: usize = 100;
/// Longest typed chip value (type, author), as the library filter.
pub const MAX_SMART_TEXT_BYTES: usize = 1024;
/// Smart collections one library may hold.
pub const MAX_SMART_COLLECTIONS: usize = 1000;

/// Conditions the Search tab adds as chips. All are ANDed with the DSL and with each other.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmartFilter {
    /// Inclusive publication years (1..=9999); an open end is `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_from: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_to: Option<i32>,
    /// Has a PDF attachment (`true`) or none (`false`), the library filter's predicate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_pdf: Option<bool>,
    /// Exact persisted type, as the library filter compares it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_type: Option<String>,
    /// Literal part of an author's name, as the library filter compares it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Every listed tag is required (by ID).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TagId>,
    /// Direct membership in every listed collection is required (by ID).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<CollectionId>,
}

impl SmartFilter {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    fn validate(mut self) -> Result<Self, ServiceError> {
        for year in [self.year_from, self.year_to].into_iter().flatten() {
            if !(1..=9999).contains(&year) {
                return Err(invalid("years must be 1..=9999"));
            }
        }
        if let (Some(from), Some(to)) = (self.year_from, self.year_to)
            && from > to
        {
            return Err(invalid("inverted year range"));
        }
        for value in [&mut self.paper_type, &mut self.author]
            .into_iter()
            .flatten()
        {
            let trimmed = value.trim();
            if trimmed.is_empty() || trimmed.len() > MAX_SMART_TEXT_BYTES || trimmed.contains('\0')
            {
                return Err(invalid(
                    "type and author must be nonblank, at most 1024 bytes and contain no NUL",
                ));
            }
            *value = trimmed.to_owned();
        }
        dedup(&mut self.tags);
        dedup(&mut self.collections);
        if self.tags.len() > MAX_SMART_IDS
            || self.collections.len() > MAX_SMART_IDS
            || self.tags.iter().any(|t| t.0.is_nil())
            || self.collections.iter().any(|c| c.0.is_nil())
        {
            return Err(invalid(
                "at most 100 non-nil tag IDs and 100 non-nil collection IDs",
            ));
        }
        Ok(self)
    }
    /// The conditions the full-text search applies itself (so that they narrow its
    /// short-term scan exactly like the Search tab's chips).
    pub fn match_scope(&self) -> MatchScope {
        let year =
            |y: Option<i32>, open: u16| y.and_then(|y| u16::try_from(y).ok()).unwrap_or(open);
        MatchScope {
            tags: self.tags.clone(),
            collections: self.collections.clone(),
            years: (self.year_from.is_some() || self.year_to.is_some())
                .then(|| (year(self.year_from, 1), year(self.year_to, 9999))),
            has_pdf: self.has_pdf == Some(true),
            // Found by the repository, which has the library's predicates (`needs_prefilter`).
            papers: None,
        }
    }
    /// Whether a chip is one the search DSL cannot say (Type, Author, no PDF): the Search
    /// tab then searches only the papers a library query with the chips finds first, so the
    /// evaluation narrows its search to those papers too (`MatchScope::papers`).
    pub fn needs_prefilter(&self) -> bool {
        self.paper_type.is_some() || self.author.is_some() || self.has_pdf == Some(false)
    }
}

fn dedup<T: PartialEq + Copy>(ids: &mut Vec<T>) {
    let mut seen = Vec::with_capacity(ids.len());
    ids.retain(|id| {
        if seen.contains(id) {
            false
        } else {
            seen.push(*id);
            true
        }
    });
}

/// One saved search. `query` is canonical DSL text, possibly empty when `filter` alone
/// says what the collection holds; `sources` is the Search tab's target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmartQuery {
    pub version: u32,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub sources: SourceSet,
    #[serde(default)]
    pub filter: SmartFilter,
}

impl SmartQuery {
    /// Validate and canonicalize a new definition (at version `SMART_QUERY_VERSION`).
    /// A definition without any condition is rejected: it would list every paper.
    pub fn new(text: &str, sources: SourceSet, filter: SmartFilter) -> Result<Self, ServiceError> {
        Self {
            version: SMART_QUERY_VERSION,
            query: text.to_owned(),
            sources,
            filter,
        }
        .canonicalize()
    }
    /// The canonical, validated form of this definition (idempotent).
    pub fn canonicalize(self) -> Result<Self, ServiceError> {
        if self.version != SMART_QUERY_VERSION {
            return Err(invalid(&format!(
                "unsupported smart collection query version {}",
                self.version
            )));
        }
        let text = self.query.trim();
        let query = if text.is_empty() {
            String::new()
        } else {
            let parsed = query::parse(text).map_err(parse_error)?;
            let canonical = query::canonical(&parsed);
            if canonical.len() > query::MAX_INPUT_BYTES {
                return Err(invalid("the canonical query exceeds 8192 UTF-8 bytes"));
            }
            canonical
        };
        let filter = self.filter.validate()?;
        if query.is_empty() && filter.is_empty() {
            return Err(invalid(
                "a smart collection needs a search text or at least one filter",
            ));
        }
        if !query.is_empty() && self.sources.sources().is_empty() {
            return Err(invalid("search at least one of papers, PDF text or notes"));
        }
        Ok(Self {
            version: SMART_QUERY_VERSION,
            query,
            sources: self.sources,
            filter,
        })
    }
    /// Why a stored definition cannot be evaluated, if it cannot: unknown version, text
    /// that no longer parses or is not canonical, or invalid filter values.
    pub fn check(&self) -> Result<(), ServiceError> {
        let canonical = self.clone().canonicalize()?;
        if canonical != *self {
            return Err(invalid(
                "the stored smart collection query is not canonical",
            ));
        }
        Ok(())
    }
}

fn parse_error(errors: query::ParseErrors) -> ServiceError {
    let reason = errors
        .diagnostics
        .first()
        .map(|d| d.code.message())
        .unwrap_or("invalid query");
    invalid(reason)
}

fn invalid(reason: &str) -> ServiceError {
    ServiceError::InvalidInput(reason.into())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartCollection {
    pub id: SmartCollectionId,
    pub name: String,
    pub sort_order: i64,
    /// Incremented by every successful update (rename or query edit). Views and cached
    /// results are tied to `(id, revision)`, never to the name.
    pub revision: i64,
    /// The stored definition as read. When it is not valid any more (`error`), unreadable
    /// parts are left at their defaults.
    pub query: SmartQuery,
    /// Why the stored definition cannot be evaluated; listing its members then fails with
    /// `InvalidInput` (an error state, never "every paper").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SmartCollectionInput {
    pub name: String,
    pub query: SmartQuery,
    #[serde(default)]
    pub sort_order: i64,
}

impl SmartCollectionInput {
    pub fn new(name: impl Into<String>, query: SmartQuery) -> Self {
        Self {
            name: name.into(),
            query,
            sort_order: 0,
        }
    }
    /// The display name (shared organization rules) and canonical definition to store.
    pub fn validate(&self) -> Result<(String, SmartQuery), ServiceError> {
        let name =
            organization_name(&self.name).map_err(|e| ServiceError::InvalidInput(e.to_string()))?;
        Ok((name, self.query.clone().canonicalize()?))
    }
}

/// Storage port. Writes validate through `SmartCollectionInput::validate`.
pub trait SmartCollectionLibrary {
    fn create(&mut self, input: SmartCollectionInput) -> Result<SmartCollection, ServiceError>;
    fn get(&self, id: SmartCollectionId) -> Result<Option<SmartCollection>, ServiceError>;
    /// In (sort_order, name, UUID) order.
    fn list(&self) -> Result<Vec<SmartCollection>, ServiceError>;
    /// Replaces name, definition and order; bumps `revision`. Missing: `NotFound`.
    fn update(
        &mut self,
        id: SmartCollectionId,
        input: SmartCollectionInput,
    ) -> Result<SmartCollection, ServiceError>;
    /// Removes the definition only; papers and normal collections are untouched.
    fn delete(&mut self, id: SmartCollectionId) -> Result<(), ServiceError>;
}

pub struct SmartCollectionService<R> {
    repository: R,
}
impl<R: SmartCollectionLibrary> SmartCollectionService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }
    pub fn create(&mut self, input: SmartCollectionInput) -> Result<SmartCollection, ServiceError> {
        input.validate()?;
        self.repository.create(input)
    }
    pub fn get(&self, id: SmartCollectionId) -> Result<SmartCollection, ServiceError> {
        self.repository.get(id)?.ok_or(ServiceError::NotFound)
    }
    pub fn list(&self) -> Result<Vec<SmartCollection>, ServiceError> {
        self.repository.list()
    }
    pub fn update(
        &mut self,
        id: SmartCollectionId,
        input: SmartCollectionInput,
    ) -> Result<SmartCollection, ServiceError> {
        input.validate()?;
        self.repository.update(id, input)
    }
    pub fn delete(&mut self, id: SmartCollectionId) -> Result<(), ServiceError> {
        self.repository.delete(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn new_definitions_are_canonical_and_need_a_condition() {
        let q = SmartQuery::new(
            "  Tag:Anode   lithium ",
            SourceSet::default(),
            SmartFilter::default(),
        )
        .unwrap();
        assert_eq!(q.query, "tag:anode lithium");
        assert_eq!(q.version, SMART_QUERY_VERSION);
        q.check().unwrap();
        assert_eq!(q.clone().canonicalize().unwrap(), q);
        assert!(matches!(
            SmartQuery::new(" ", SourceSet::default(), SmartFilter::default()),
            Err(ServiceError::InvalidInput(_))
        ));
        let only_filter = SmartQuery::new(
            "",
            SourceSet::default(),
            SmartFilter {
                has_pdf: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(only_filter.query, "");
    }

    #[test]
    fn invalid_definitions_are_rejected_with_a_reason() {
        let err = |text: &str, filter: SmartFilter| match SmartQuery::new(
            text,
            SourceSet::default(),
            filter,
        ) {
            Err(ServiceError::InvalidInput(reason)) => reason,
            other => panic!("{text:?}: {other:?}"),
        };
        assert!(err("tag:", SmartFilter::default()).contains("non-whitespace"));
        assert!(err("a OR b", SmartFilter::default()).contains("Boolean"));
        let years = SmartFilter {
            year_from: Some(2024),
            year_to: Some(2020),
            ..Default::default()
        };
        assert!(err("x", years).contains("inverted"));
        let nil = SmartFilter {
            tags: vec![TagId(Uuid::nil())],
            ..Default::default()
        };
        assert!(err("x", nil).contains("non-nil"));
        let none = SourceSet {
            bibliographic: false,
            annotations: false,
            pages: false,
        };
        assert!(SmartQuery::new("x", none, SmartFilter::default()).is_err());
    }

    #[test]
    fn stored_definitions_that_do_not_check_are_errors_not_everything() {
        let mut q =
            SmartQuery::new("lithium", SourceSet::default(), SmartFilter::default()).unwrap();
        q.version = 2;
        assert!(q.check().is_err());
        let mut q =
            SmartQuery::new("lithium", SourceSet::default(), SmartFilter::default()).unwrap();
        q.query = "\"open".into();
        assert!(q.check().is_err());
        q.query = "Lithium  ".into();
        assert!(q.check().is_err(), "non-canonical text is reported");
        q.query = String::new();
        assert!(
            q.check().is_err(),
            "an empty definition never lists everything"
        );
    }

    #[test]
    fn duplicate_ids_are_a_set_and_scope_carries_chip_conditions() {
        let tag = TagId(Uuid::from_u128(7));
        let q = SmartQuery::new(
            "x",
            SourceSet::default(),
            SmartFilter {
                tags: vec![tag, tag],
                year_from: Some(2020),
                has_pdf: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(q.filter.tags, vec![tag]);
        let scope = q.filter.match_scope();
        assert_eq!(scope.years, Some((2020, 9999)));
        assert!(scope.has_pdf);
        assert_eq!(scope.tags, vec![tag]);
        // Tags, years and has-PDF are DSL conditions: no chip scope is needed.
        assert!(!q.filter.needs_prefilter() && scope.papers.is_none());
        for filter in [
            SmartFilter {
                paper_type: Some("article".into()),
                ..Default::default()
            },
            SmartFilter {
                author: Some("Tanaka".into()),
                ..Default::default()
            },
            SmartFilter {
                has_pdf: Some(false),
                ..Default::default()
            },
        ] {
            assert!(filter.needs_prefilter(), "{filter:?}");
        }
    }

    #[test]
    fn input_validates_the_name_with_the_shared_rules() {
        let q = SmartQuery::new("x", SourceSet::default(), SmartFilter::default()).unwrap();
        let (name, _) = SmartCollectionInput::new("  Recent   reading ", q.clone())
            .validate()
            .unwrap();
        assert_eq!(name, "Recent reading");
        assert!(SmartCollectionInput::new(" ", q).validate().is_err());
    }

    #[test]
    fn json_shape_is_stable_and_strict() {
        let q = SmartQuery::new(
            "lithium",
            SourceSet::default(),
            SmartFilter {
                year_from: Some(2020),
                ..Default::default()
            },
        )
        .unwrap();
        let json = serde_json::to_value(&q).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "version": 1,
                "query": "lithium",
                "sources": {"bibliographic": true, "annotations": true, "pages": true},
                "filter": {"year_from": 2020}
            })
        );
        let mut bad = json.clone();
        bad["extra"] = serde_json::json!(1);
        assert!(serde_json::from_value::<SmartQuery>(bad).is_err());
    }
}
