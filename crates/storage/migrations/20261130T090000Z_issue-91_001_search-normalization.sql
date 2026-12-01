-- #91: search text normalization version 1 (NFKC, sub/superscript digits, dashes; Greek
-- names are a query-side expansion). See docs/ADR/search-normalization.md.
--
-- The normalized text is not stored. The version-1 FTS tables index
-- cm_search_normalize_v1(column) of the #18 projection, and their external content is a
-- view applying the same deterministic function, so FTS5 integrity-check, 'rebuild' and
-- 'delete' always see exactly the indexed text while snippets keep the original text.
-- cm_storage registers the function on every library connection; a connection without it
-- cannot write papers, annotations or pages (the write fails, the index never drifts).
--
-- Existing libraries are not reindexed by this migration: `normalization` stays 0 and
-- searches keep using the #18 indexes (raw text) until the resumable `search.rebuild` job
-- has copied every projection row, in ascending id order recorded in
-- `normalized_through`, into the version-1 indexes and switched in one transaction. An
-- empty library switches at once. Afterwards the #18 indexes are emptied ('delete-all')
-- and no longer maintained; their tables stay so the schema does not depend on state.
ALTER TABLE search_index_state ADD COLUMN normalization INTEGER NOT NULL DEFAULT 0
    CHECK(normalization IN (0, 1));
-- Version-1 indexes hold exactly the projection rows with id <= normalized_through
-- (9223372036854775807 once complete).
ALTER TABLE search_index_state ADD COLUMN normalized_through INTEGER NOT NULL DEFAULT 0
    CHECK(normalized_through >= 0);

CREATE VIEW search_documents_v1 AS
SELECT d.id AS id,
       cm_search_normalize_v1(d.title) AS title,
       cm_search_normalize_v1(d.authors) AS authors,
       cm_search_normalize_v1(d.abstract) AS abstract,
       cm_search_normalize_v1(d.journal) AS journal,
       cm_search_normalize_v1(d.tags) AS tags,
       cm_search_normalize_v1(d.identifiers) AS identifiers,
       cm_search_normalize_v1(d.notes) AS notes,
       cm_search_normalize_v1(d.body) AS body
  FROM search_documents d
 WHERE d.id <= (SELECT s.normalized_through FROM search_index_state s WHERE s.id = 1);

CREATE VIRTUAL TABLE search_fts_words_v1 USING fts5(
    title, authors, abstract, journal, tags, identifiers, notes, body,
    content = 'search_documents_v1', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 1'
);
CREATE VIRTUAL TABLE search_fts_trigram_v1 USING fts5(
    title, authors, abstract, journal, tags, notes, body,
    content = 'search_documents_v1', content_rowid = 'id',
    tokenize = 'trigram'
);

-- #18 (version 0) indexes: maintained only while they are the active indexes.
DROP TRIGGER search_documents_ai;
DROP TRIGGER search_documents_ad;
DROP TRIGGER search_documents_au;
CREATE TRIGGER search_documents_ai AFTER INSERT ON search_documents
WHEN (SELECT suspended = 0 AND normalization = 0 FROM search_index_state WHERE id = 1)
BEGIN
    INSERT INTO search_fts_words(rowid, title, authors, abstract, journal, tags, identifiers, notes, body)
    VALUES (new.id, new.title, new.authors, new.abstract, new.journal, new.tags, new.identifiers, new.notes, new.body);
    INSERT INTO search_fts_trigram(rowid, title, authors, abstract, journal, tags, notes, body)
    VALUES (new.id, new.title, new.authors, new.abstract, new.journal, new.tags, new.notes, new.body);
END;
CREATE TRIGGER search_documents_ad AFTER DELETE ON search_documents
WHEN (SELECT suspended = 0 AND normalization = 0 FROM search_index_state WHERE id = 1)
BEGIN
    INSERT INTO search_fts_words(search_fts_words, rowid, title, authors, abstract, journal, tags, identifiers, notes, body)
    VALUES ('delete', old.id, old.title, old.authors, old.abstract, old.journal, old.tags, old.identifiers, old.notes, old.body);
    INSERT INTO search_fts_trigram(search_fts_trigram, rowid, title, authors, abstract, journal, tags, notes, body)
    VALUES ('delete', old.id, old.title, old.authors, old.abstract, old.journal, old.tags, old.notes, old.body);
END;
CREATE TRIGGER search_documents_au AFTER UPDATE ON search_documents
WHEN (SELECT suspended = 0 AND normalization = 0 FROM search_index_state WHERE id = 1)
BEGIN
    INSERT INTO search_fts_words(search_fts_words, rowid, title, authors, abstract, journal, tags, identifiers, notes, body)
    VALUES ('delete', old.id, old.title, old.authors, old.abstract, old.journal, old.tags, old.identifiers, old.notes, old.body);
    INSERT INTO search_fts_trigram(search_fts_trigram, rowid, title, authors, abstract, journal, tags, notes, body)
    VALUES ('delete', old.id, old.title, old.authors, old.abstract, old.journal, old.tags, old.notes, old.body);
    INSERT INTO search_fts_words(rowid, title, authors, abstract, journal, tags, identifiers, notes, body)
    VALUES (new.id, new.title, new.authors, new.abstract, new.journal, new.tags, new.identifiers, new.notes, new.body);
    INSERT INTO search_fts_trigram(rowid, title, authors, abstract, journal, tags, notes, body)
    VALUES (new.id, new.title, new.authors, new.abstract, new.journal, new.tags, new.notes, new.body);
END;

-- Version-1 indexes: rows the rebuild job has reached (projection ids never change). Only
-- changes of indexed text reindex a row (moving an attachment to another paper does not).
CREATE TRIGGER search_documents_v1_ai AFTER INSERT ON search_documents
WHEN (SELECT suspended = 0 AND new.id <= normalized_through FROM search_index_state WHERE id = 1)
BEGIN
    INSERT INTO search_fts_words_v1(rowid, title, authors, abstract, journal, tags, identifiers, notes, body)
    VALUES (new.id, cm_search_normalize_v1(new.title), cm_search_normalize_v1(new.authors), cm_search_normalize_v1(new.abstract), cm_search_normalize_v1(new.journal), cm_search_normalize_v1(new.tags), cm_search_normalize_v1(new.identifiers), cm_search_normalize_v1(new.notes), cm_search_normalize_v1(new.body));
    INSERT INTO search_fts_trigram_v1(rowid, title, authors, abstract, journal, tags, notes, body)
    VALUES (new.id, cm_search_normalize_v1(new.title), cm_search_normalize_v1(new.authors), cm_search_normalize_v1(new.abstract), cm_search_normalize_v1(new.journal), cm_search_normalize_v1(new.tags), cm_search_normalize_v1(new.notes), cm_search_normalize_v1(new.body));
END;
CREATE TRIGGER search_documents_v1_ad AFTER DELETE ON search_documents
WHEN (SELECT suspended = 0 AND old.id <= normalized_through FROM search_index_state WHERE id = 1)
BEGIN
    INSERT INTO search_fts_words_v1(search_fts_words_v1, rowid, title, authors, abstract, journal, tags, identifiers, notes, body)
    VALUES ('delete', old.id, cm_search_normalize_v1(old.title), cm_search_normalize_v1(old.authors), cm_search_normalize_v1(old.abstract), cm_search_normalize_v1(old.journal), cm_search_normalize_v1(old.tags), cm_search_normalize_v1(old.identifiers), cm_search_normalize_v1(old.notes), cm_search_normalize_v1(old.body));
    INSERT INTO search_fts_trigram_v1(search_fts_trigram_v1, rowid, title, authors, abstract, journal, tags, notes, body)
    VALUES ('delete', old.id, cm_search_normalize_v1(old.title), cm_search_normalize_v1(old.authors), cm_search_normalize_v1(old.abstract), cm_search_normalize_v1(old.journal), cm_search_normalize_v1(old.tags), cm_search_normalize_v1(old.notes), cm_search_normalize_v1(old.body));
END;
CREATE TRIGGER search_documents_v1_au
AFTER UPDATE OF title, authors, abstract, journal, tags, identifiers, notes, body ON search_documents
WHEN (SELECT suspended = 0 AND old.id <= normalized_through FROM search_index_state WHERE id = 1)
BEGIN
    INSERT INTO search_fts_words_v1(search_fts_words_v1, rowid, title, authors, abstract, journal, tags, identifiers, notes, body)
    VALUES ('delete', old.id, cm_search_normalize_v1(old.title), cm_search_normalize_v1(old.authors), cm_search_normalize_v1(old.abstract), cm_search_normalize_v1(old.journal), cm_search_normalize_v1(old.tags), cm_search_normalize_v1(old.identifiers), cm_search_normalize_v1(old.notes), cm_search_normalize_v1(old.body));
    INSERT INTO search_fts_trigram_v1(search_fts_trigram_v1, rowid, title, authors, abstract, journal, tags, notes, body)
    VALUES ('delete', old.id, cm_search_normalize_v1(old.title), cm_search_normalize_v1(old.authors), cm_search_normalize_v1(old.abstract), cm_search_normalize_v1(old.journal), cm_search_normalize_v1(old.tags), cm_search_normalize_v1(old.notes), cm_search_normalize_v1(old.body));
    INSERT INTO search_fts_words_v1(rowid, title, authors, abstract, journal, tags, identifiers, notes, body)
    VALUES (new.id, cm_search_normalize_v1(new.title), cm_search_normalize_v1(new.authors), cm_search_normalize_v1(new.abstract), cm_search_normalize_v1(new.journal), cm_search_normalize_v1(new.tags), cm_search_normalize_v1(new.identifiers), cm_search_normalize_v1(new.notes), cm_search_normalize_v1(new.body));
    INSERT INTO search_fts_trigram_v1(rowid, title, authors, abstract, journal, tags, notes, body)
    VALUES (new.id, cm_search_normalize_v1(new.title), cm_search_normalize_v1(new.authors), cm_search_normalize_v1(new.abstract), cm_search_normalize_v1(new.journal), cm_search_normalize_v1(new.tags), cm_search_normalize_v1(new.notes), cm_search_normalize_v1(new.body));
END;

-- A library without indexed documents needs no rebuild.
UPDATE search_index_state SET normalization = 1, normalized_through = 9223372036854775807
 WHERE id = 1 AND NOT EXISTS (SELECT 1 FROM search_documents);
