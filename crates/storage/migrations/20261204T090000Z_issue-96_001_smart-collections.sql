-- #96 (M6-13): smart collections, named saved searches. Membership is never stored: it is
-- evaluated from the definition whenever the collection is listed (docs/ADR/
-- library-organization-query.md, "Smart collections").
--
-- `query` is the canonical #46 DSL text (possibly empty when the filter alone defines the
-- collection) and `query_version` the version of the definition's meaning. `options_json`
-- holds the rest of a version-1 definition: {"sources": {...}, "filter": {...}}, with tags
-- and collections by ID. A row whose version the application does not know, or whose
-- definition no longer validates, is listed with an error and has no members; it is never
-- widened to every paper. Deleting a smart collection removes this row only.
CREATE TABLE smart_collections (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id) = 36),
    name TEXT NOT NULL CHECK(length(trim(name)) > 0),
    sort_order INTEGER NOT NULL DEFAULT 0,
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision >= 1),
    query_version INTEGER NOT NULL CHECK(query_version >= 1),
    query TEXT NOT NULL,
    options_json TEXT NOT NULL CHECK(json_valid(options_json)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX smart_collections_order ON smart_collections(sort_order, name, id);
