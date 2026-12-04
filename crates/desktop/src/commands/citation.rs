use super::{Command, Requirement};

/// #97 (M6-14) quick copy of citations. `citation.copy` (#16, ⌘⇧C, Vim `y`) copies in the
/// format chosen last; each format also has its own command (palette, menus, a user keymap),
/// and "Copy Citation As…" (⌥⌘C) opens the format menu. All of them act on the selected
/// papers in list order (`Requirement::Cite`).
pub mod ids {
    pub use super::super::ids::COPY;
    pub const COPY_AS: &str = "citation.copy_as";
    pub const ACS: &str = "citation.copy_acs";
    pub const RSC: &str = "citation.copy_rsc";
    pub const NATURE: &str = "citation.copy_nature";
    pub const IEEE: &str = "citation.copy_ieee";
    pub const APA: &str = "citation.copy_apa";
    pub const BIBTEX: &str = "citation.copy_bibtex";
    pub const RIS: &str = "citation.copy_ris";
}

pub fn citation_commands() -> Vec<Command> {
    use Requirement::Cite;
    let commands = super::rows([
        (
            ids::COPY_AS,
            "Copy Citation As…",
            "Choose ACS, RSC, Nature, IEEE, APA, BibTeX or RIS for the selected papers",
            Cite,
        ),
        (
            ids::ACS,
            "Copy Citation as ACS",
            "American Chemical Society style, one line per paper in list order",
            Cite,
        ),
        (
            ids::RSC,
            "Copy Citation as RSC",
            "Royal Society of Chemistry style, one line per paper in list order",
            Cite,
        ),
        (
            ids::NATURE,
            "Copy Citation as Nature",
            "Nature style, one line per paper in list order",
            Cite,
        ),
        (
            ids::IEEE,
            "Copy Citation as IEEE",
            "IEEE style, numbered [1], [2]… in list order",
            Cite,
        ),
        (
            ids::APA,
            "Copy Citation as APA",
            "APA 7th edition style, one line per paper in list order",
            Cite,
        ),
        (
            ids::BIBTEX,
            "Copy as BibTeX",
            "BibTeX entries of the selected papers in list order",
            Cite,
        ),
        (
            ids::RIS,
            "Copy as RIS",
            "RIS records of the selected papers in list order",
            Cite,
        ),
    ]);
    use crate::ui::icons::Icon;
    let icons: Vec<(&str, Icon)> = commands
        .iter()
        .map(|c| {
            (
                c.id,
                if c.id == ids::COPY_AS {
                    Icon::Copy
                } else {
                    Icon::Quote
                },
            )
        })
        .collect();
    super::with_icons(commands, &icons)
}
