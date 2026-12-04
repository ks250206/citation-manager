//! Feature-local organization requests; no lifecycle/auth envelope.
use crate::domain::*;
pub use cm_core::{
    collections::CollectionInput,
    smart_collections::{
        SMART_QUERY_VERSION, SmartCollection, SmartCollectionInput, SmartFilter, SmartQuery,
    },
    tags::TagInput,
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum OrganizationRequest {
    List,
    ForPaper(PaperId),
    CreateCollection(CollectionInput),
    UpdateCollection(CollectionId, CollectionInput),
    DeleteCollection(CollectionId),
    CollectionMember(PaperId, CollectionId, bool),
    CreateTag(TagInput),
    UpdateTag(TagId, TagInput),
    DeleteTag(TagId),
    TagMember(PaperId, TagId, bool),
    /// Atomic move of one paper: added to `to` and removed from `from` in one transaction
    /// (nothing changes if either collection is missing). `(paper, from, to)`.
    MoveCollectionMember(PaperId, CollectionId, CollectionId),
    /// #96 smart collections (saved searches). Writes are IPC-only (the desktop); REST, MCP
    /// and the CLI read them through `List` and list members with `LibraryQuery`.
    CreateSmartCollection(SmartCollectionInput),
    /// Rename and query edit: the whole definition is replaced and `revision` bumped.
    UpdateSmartCollection(SmartCollectionId, SmartCollectionInput),
    /// Removes the definition only, never papers.
    DeleteSmartCollection(SmartCollectionId),
}
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Organization {
    pub collections: Vec<Collection>,
    pub tags: Vec<Tag>,
    /// #96 smart collections in (sort_order, name, ID) order, with their definitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub smart_collections: Vec<SmartCollection>,
    /// #27 the collection/tag a create/update request produced (REST returns only this).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<OrganizationItem>,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum OrganizationItem {
    Collection(Collection),
    Tag(Tag),
    /// Boxed: a definition is much larger than the other items (one reply size for all).
    SmartCollection(Box<SmartCollection>),
}
