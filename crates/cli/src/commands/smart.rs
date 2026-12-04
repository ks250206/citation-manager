//! #96 `papers smart list|show`: smart collections (saved searches), read-only. Members
//! are evaluated by papersd for every page; nothing here creates or edits a definition.
use super::{organization, paper_summary, parse_id, unexpected};
use crate::{
    args::{Smart, SmartShowArgs, SortKey},
    connect::{Daemon, INTERACTIVE},
    output::{CliError, Kind, Report},
};
use cm_protocol::{
    domain::SmartCollectionId,
    ipc::{Command as Ipc, Reply},
    library_query::{
        LibraryCursor, LibraryFilter, LibraryQuery, LibrarySort, SortDirection, SortField,
    },
    organization::{Organization, SmartCollection},
};
use serde_json::{Value, json};

pub fn run(daemon: &mut dyn Daemon, command: &Smart) -> Result<Report, CliError> {
    match command {
        Smart::List => list(daemon),
        Smart::Show(args) => show(daemon, args),
    }
}

fn smart_json(smart: &SmartCollection) -> Value {
    json!({
        "id": smart.id.0,
        "name": smart.name,
        "revision": smart.revision,
        "version": smart.query.version,
        "query": smart.query.query,
        "sources": smart.query.sources,
        "filter": smart.query.filter,
        "error": smart.error,
    })
}

fn describe(smart: &SmartCollection) -> String {
    let query = if smart.query.query.is_empty() {
        "(filters only)".to_owned()
    } else {
        smart.query.query.clone()
    };
    match &smart.error {
        Some(error) => format!("{}  {}  {query}  [error: {error}]", smart.id.0, smart.name),
        None => format!("{}  {}  {query}", smart.id.0, smart.name),
    }
}

fn list(daemon: &mut dyn Daemon) -> Result<Report, CliError> {
    let org = organization(daemon)?;
    let mut report = Report::new(json!({
        "smart_collections": org.smart_collections.iter().map(smart_json).collect::<Vec<_>>(),
        "count": org.smart_collections.len(),
    }));
    report.text = org.smart_collections.iter().map(describe).collect();
    Ok(report)
}

/// Smart collection by ID or by (whitespace-collapsed) name; ambiguous names need the ID.
pub fn find_smart(org: &Organization, raw: &str) -> Result<SmartCollection, CliError> {
    if let Ok(id) = parse_id::<SmartCollectionId>(raw, "smart collection")
        && let Some(found) = org.smart_collections.iter().find(|s| s.id == id)
    {
        return Ok(found.clone());
    }
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let found: Vec<&SmartCollection> = org
        .smart_collections
        .iter()
        .filter(|s| s.name == name)
        .collect();
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(CliError::new(
            Kind::NotFound,
            format!("no smart collection named {raw:?}"),
        )),
        many => Err(CliError::new(
            Kind::Conflict,
            format!(
                "smart collection name {raw:?} is ambiguous; use one of the IDs: {}",
                many.iter()
                    .map(|s| s.id.0.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

fn show(daemon: &mut dyn Daemon, args: &SmartShowArgs) -> Result<Report, CliError> {
    let org = organization(daemon)?;
    let smart = find_smart(&org, &args.smart)?;
    if let Some(error) = &smart.error {
        return Err(CliError::new(
            Kind::InvalidInput,
            format!(
                "smart collection {:?} cannot be evaluated: {error}",
                smart.name
            ),
        ));
    }
    let query = LibraryQuery {
        filter: LibraryFilter {
            smart_collection: Some(smart.id),
            ..LibraryFilter::default()
        },
        sort: LibrarySort {
            field: match args.sort {
                SortKey::Id => SortField::Id,
                SortKey::Title => SortField::Title,
                SortKey::Year => SortField::Year,
                SortKey::Created => SortField::CreatedAt,
                SortKey::Updated => SortField::UpdatedAt,
            },
            direction: if args.desc {
                SortDirection::Desc
            } else {
                SortDirection::Asc
            },
        },
        after: args
            .cursor
            .clone()
            .map(LibraryCursor::from_encoded)
            .transpose()
            .map_err(|e| CliError::usage(format!("invalid --cursor: {e}")))?,
        limit: args.limit,
    };
    let page = match daemon.call(Ipc::Query(query), INTERACTIVE)? {
        Reply::Page(page) => page,
        _ => return Err(unexpected()),
    };
    let mut report = Report::new(json!({
        "smart_collection": smart_json(&smart),
        "papers": page.papers.iter().map(paper_summary).collect::<Vec<_>>(),
        "count": page.papers.len(),
        "next_cursor": page.next.as_ref().map(|c| c.as_str()),
    }));
    report.text.push(describe(&smart));
    for p in &page.papers {
        report.text.push(format!(
            "{}  {}  {}",
            p.id.0,
            p.bibliography
                .year
                .map(|y| y.to_string())
                .unwrap_or_else(|| "----".into()),
            p.title
        ));
    }
    if let Some(next) = &page.next {
        report
            .text
            .push(format!("next: --cursor {}", next.as_str()));
    }
    Ok(report)
}
