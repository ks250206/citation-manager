use super::*;
impl LibraryView {
    pub(super) fn cancel_preview(&mut self) -> bool {
        let client = self.client.clone();
        let result = self.reviews.cancel_active(|id| {
            client.import(ImportRequestUi::Cancel(id.clone()), Box::new(|_| {}))
        });
        self.review_transition(result)
    }
    pub(super) fn pause_file_review(&mut self) -> bool {
        let client = self.client.clone();
        let result = self
            .reviews
            .pause_file(|id| client.import(ImportRequestUi::Cancel(id.clone()), Box::new(|_| {})));
        self.review_transition(result)
    }
    pub(super) fn resume_file_review(&mut self) -> bool {
        let had_paused_file = self.reviews.paused_file.is_some();
        let client = self.client.clone();
        let result = self
            .reviews
            .resume_file(|id| client.import(ImportRequestUi::Cancel(id.clone()), Box::new(|_| {})));
        let resumed = self.review_transition(result);
        if resumed
            && had_paused_file
            && let Some(parsed) = &self.parsed
        {
            self.diagnostics = vec![parsed.migration_notice.clone()];
            self.diagnostics.extend(parsed.diagnostics.iter().map(|d| {
                format!(
                    "{} line {}: {}",
                    if d.error { "ERROR" } else { "Warning" },
                    d.line,
                    d.message
                )
            }));
            self.diagnostics.push(format!("Resumed at {} / {} processed; {} committed, {} skipped. Earlier commits remain saved.", self.reviews.active.batch_start, self.reviews.active.total, self.reviews.active.committed, self.reviews.active.skipped));
        }
        resumed
    }
    fn review_transition(&mut self, result: Result<(), ServiceError>) -> bool {
        if let Err(error) = result {
            self.message =
                format!("Cannot release current preview: {error}. Retry before switching imports");
            self.error = true;
            false
        } else {
            true
        }
    }
    fn cancel_review(&mut self, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        if !self.cancel_preview() {
            cx.notify();
            return;
        }
        self.reviews.active.from_file = false;
        self.reviews.active.total = self.reviews.active.batch_start;
        let from_add = self.add.review_note.take().is_some();
        self.go_screen(Screen::Library, cx);
        self.status(
            if self.reviews.paused_file.is_some() {
                "Current preview cancelled. Earlier commits remain saved; bibliography stays paused until explicit Resume in Import review"
            } else {
                "Cancelled. Earlier commits remain saved; no later batch will run"
            },
            false,
            cx,
        );
        if from_add {
            self.add_retry_failed(cx);
        }
    }
    pub(super) fn start_manual_preview(&mut self, draft: PaperDraft, cx: &mut Context<Self>) {
        if self.locked() {
            return;
        }
        self.invalidate_doi();
        if !self.pause_file_review() {
            cx.notify();
            return;
        }
        self.add.review_note = None;
        // #92 a form opened from Add Papers files the paper where the dialog said.
        let destination = match self.add.manual_destination.clone() {
            Some(destination) => self.bind(destination),
            None => self.bind_destination(),
        };
        self.call(Lane::Import, Event::Import, |c, done| {
            c.import(
                ImportRequestUi::Preview(ImportRequest {
                    candidates: vec![draft],
                    destination,
                }),
                done,
            )
        });
        self.go_screen(Screen::Import, cx);
        self.status(
            "Preparing normalized preview and duplicate differences…",
            false,
            cx,
        );
        self.lock_fields(cx);
    }
    pub(super) fn import_reply(
        &mut self,
        result: Result<ImportReply, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        // #92 the reply may be one Add Papers waits for: it continues that flow after the
        // usual bookkeeping below.
        let add = self.add.flow.take();
        match result {
            Ok(ImportReply::Parsed(parsed)) => {
                self.reviews.active.total = parsed.records;
                self.reviews.active.from_file = true;
                self.diagnostics = vec![parsed.migration_notice.clone()];
                self.diagnostics.extend(parsed.diagnostics.iter().map(|d| {
                    format!(
                        "{} line {}: {}",
                        if d.error { "ERROR" } else { "Warning" },
                        d.line,
                        d.message
                    )
                }));
                let records = parsed.records;
                let errors = parsed.diagnostics.iter().filter(|d| d.error).count();
                self.parsed = Some(parsed);
                self.status(
                    "Parsed. Review file diagnostics, then request a bounded preview",
                    false,
                    cx,
                );
                if add == Some(add_ui::Flow::Parse) {
                    self.add_parsed(records, errors, cx);
                }
            }
            Ok(ImportReply::Preview(preview)) => {
                self.reviews.active.set_preview(preview);
                self.merge_fields.clear();
                self.merge_target = 0;
                self.status(
                    "Review normalized candidates, source lines and differences before choosing decisions",
                    false,
                    cx,
                );
                if let Some(add_ui::Flow::Preview { file }) = add {
                    self.add_settle(file, cx);
                }
            }
            Ok(ImportReply::Committed(outcome)) => {
                self.reviews.active.preview = None;
                self.reviews.active.decisions.clear();
                self.reviews.active.committed += outcome.created.len() + outcome.merged.len();
                self.reviews.active.skipped += outcome.skipped;
                self.reviews.active.batch_start += self.reviews.active.batch_count;
                self.diagnostics.push(format!(
                    "Committed batch: {} created, {} merged, {} skipped. Prior commits remain if you cancel.",
                    outcome.created.len(),
                    outcome.merged.len(),
                    outcome.skipped
                ));
                for row in &outcome.rows {
                    for diagnostic in &row.diagnostics {
                        self.diagnostics.push(format!(
                            "Row {:?}, {}: {}",
                            row.source.row, diagnostic.field, diagnostic.message
                        ));
                    }
                }
                self.reload(cx);
                if let Some(add_ui::Flow::Saving { title }) = add {
                    self.add_saved(&outcome, title, cx);
                    return;
                }
                let from_add = self.add.review_note.take().is_some();
                self.toast(
                    ToastKind::Success,
                    format!(
                        "Import saved: {} created, {} merged, {} skipped",
                        outcome.created.len(),
                        outcome.merged.len(),
                        outcome.skipped
                    ),
                    None,
                    cx,
                );
                self.status(
                    format!(
                        "Saved batch. {} committed / {} skipped; request next preview explicitly",
                        self.reviews.active.committed, self.reviews.active.skipped
                    ),
                    false,
                    cx,
                );
                // #92 DOIs of the same paste that could not be fetched: back to Add Papers.
                if from_add {
                    self.add_retry_failed(cx);
                }
                if !self.reviews.active.from_file {
                    // #89 the new-paper form was saved: it is not an unsaved draft any more.
                    // (#92 not for a paper Add Papers sent to the review: the form was not
                    // involved; its preview is marked by the banner note.)
                    if !from_add {
                        self.settle_new_draft();
                    }
                    let id = outcome.created.first().or(outcome.merged.first()).copied();
                    if let Some(id) = id {
                        self.load_paper(id);
                    }
                }
            }
            Ok(ImportReply::Cancelled) => self.status(
                "Preview cancelled. Earlier committed batches remain",
                false,
                cx,
            ),
            Err(e) => {
                if add.is_some() {
                    self.add_failed(&e);
                }
                self.status(format!("Import failed: {e}. Nothing in this batch was confirmed; prior commits remain. Cancel/repreview for stale state; reduce batch size for payload limits"),true,cx)
            }
        }
    }
    fn preview_next(&mut self, cx: &mut Context<Self>) {
        if self.busy(Lane::Import) || self.reviews.active.preview.is_some() {
            return;
        }
        let start = self.reviews.active.batch_start;
        let count = (self.reviews.active.total.saturating_sub(start)).min(self.batch_size);
        if count == 0 {
            return;
        }
        // #92 the destination chosen when the file was added (Add Papers), else the list's.
        let destination = match self.reviews.active.destination.clone() {
            Some(destination) => self.bind(destination),
            None => self.bind_destination(),
        };
        self.call(Lane::Import, Event::Import, |c, done| {
            c.import(
                ImportRequestUi::PreviewFile {
                    start,
                    count,
                    destination,
                },
                done,
            )
        });
        self.status("Preparing next separately reviewed preview…", false, cx);
    }
    pub(super) fn commit_review(&mut self, cx: &mut Context<Self>) {
        if self.busy(Lane::Import) || self.busy(Lane::Pdf) {
            return;
        }
        let Some(commit) = self.reviews.active.commit() else {
            self.status("Choose Create, Merge or Skip for EVERY row", true, cx);
            return;
        };
        if let Some(index) = self.reviews.active.pdf_index {
            let cancel = self.cancels.start_pdf();
            self.dispatch_pdf(PdfRequest::CommitNew {
                index,
                commit,
                cancel,
            });
        } else {
            self.call(Lane::Import, Event::Import, |c, done| {
                c.import(ImportRequestUi::Commit(commit), done)
            });
        }
        self.status("Committing reviewed decisions…", false, cx);
        self.lock_fields(cx);
    }
    pub(super) fn lookup_doi(&mut self, cx: &mut Context<Self>) {
        if self.locked() || self.busy(Lane::Doi) || !self.can_replace_editor(cx) {
            return;
        }
        let input = self.doi.read(cx).content.to_string();
        let cancel = self.cancels.start_doi();
        self.call(
            Lane::Doi,
            |result| Event::Doi(Box::new(result)),
            |c, done| c.resolve(input, cancel, done),
        );
        self.status(
            "Looking up DOI (read-only). You can cancel and use manual metadata",
            false,
            cx,
        );
    }
    pub(super) fn doi_reply(
        &mut self,
        result: Result<MetadataResolution, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        // #92 a lookup of Add Papers continues its own flow.
        let mut slot = Some(result);
        if self.add_doi_reply(&mut slot, cx) {
            return;
        }
        let Some(result) = slot else {
            return;
        };
        // Never replace forms or release a preview owned by an in-flight commit.
        // Normal request submission invalidates this ticket; keep this guard too.
        if self.locked() {
            self.invalidate_doi();
            return;
        }
        match result {
            Ok(resolution) => {
                if !self.can_replace_editor(cx) {
                    return;
                }
                self.diagnostics = resolution
                    .outcomes
                    .iter()
                    .map(|o| {
                        format!(
                            "{}: {:?}; attempts={}, cached={}",
                            o.provider.name(),
                            o.status,
                            o.attempts,
                            o.cached
                        )
                    })
                    .collect();
                self.diagnostics.extend(resolution.fields.iter().map(|f| {
                    format!(
                        "{} — {} {}: {}",
                        f.field,
                        f.provider.name(),
                        if f.selected {
                            "selected suggestion"
                        } else {
                            "alternative"
                        },
                        f.value
                    )
                }));
                self.diagnostics
                    .extend(resolution.pdf_candidates.iter().map(|p| {
                        format!(
                            "Unfetched PDF suggestion (no access/license proof): {}",
                            p.url
                        )
                    }));
                self.set_editor(None, Some(resolution.draft.clone()), cx);
                self.inspector.new_form = true;
                self.settings.details_tab = "Info".into();
                if resolution.manual_add {
                    self.go_screen(Screen::Library, cx);
                    self.status("DOI metadata unavailable/incomplete. Fill the manual title, then preview; no records saved",true,cx);
                } else {
                    let diagnostics = self.diagnostics.clone();
                    self.start_manual_preview(resolution.draft, cx);
                    self.diagnostics = diagnostics;
                }
            }
            Err(e) => self.status(
                format!("DOI lookup failed: {e}. Manual draft remains available; nothing saved"),
                true,
                cx,
            ),
        }
    }
    pub(super) fn import_screen(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.busy(Lane::Import) || self.busy(Lane::Pdf);
        let mut content=div().flex_1().min_h_0().flex().flex_col()
            .child(div().p_3().flex().gap_2()
                .child(line(format!("Import · {} / {} candidates processed · {} committed · {} skipped",self.reviews.active.batch_start,self.reviews.active.total,self.reviews.active.committed,self.reviews.active.skipped)))
                .child(button("file-diagnostics","File diagnostics / reports",true).on_click(cx.listener(|this,_,_,cx|{this.go_screen(Screen::Report,cx);cx.notify();})))
                .child(button("cancel-import","Cancel preview / stop file",!busy).on_click(cx.listener(|this,_,_,cx|this.cancel_review(cx)))))
            .child(div().px_3().child("BibTeX/RIS transfer bibliography only; PDFs, notes and organization are not migrated. File and row warnings require review."))
            .children(self.add_review_banner());
        content = content.child(div().px_3().child(self.review_destination.clone()));
        let batch_enabled = !busy && self.reviews.active.preview.is_none();
        content = content.child(
            div()
                .px_3()
                .py_2()
                .flex()
                .items_center()
                .gap_1()
                .child(hint("Rows per preview batch:").mr_1())
                .children([100usize, 50, 20, 10, 5, 1].into_iter().map(|size| {
                    list_item(
                        ("batch-size", size),
                        size.to_string(),
                        self.batch_size == size,
                    )
                    .when(!batch_enabled, |el| el.cursor_default().opacity(0.5))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.locked() || this.reviews.active.preview.is_some() {
                            return;
                        }
                        this.batch_size = size;
                        cx.notify();
                    }))
                })),
        );
        if let Some(file) = &self.reviews.paused_file {
            content = content.child(line(format!("Bibliography paused: {} / {} processed, {} committed, {} skipped. Next batch still requires a fresh preview and decisions.", file.batch_start, file.total, file.committed, file.skipped)))
                .child(button("resume-file", "Resume bibliography / cancel current preview", !busy).on_click(cx.listener(|this, _, _, cx| {
                    if this.locked() { return; }
                    if this.resume_file_review() { this.status("Bibliography resumed. Request the next preview explicitly", false, cx); } else { cx.notify(); }
                })));
        }
        if let Some(summary) = &self.reviews.replaced_file {
            content = content.child(line(summary.clone()));
        }
        if let Some(parsed) = self
            .parsed
            .as_ref()
            .filter(|_| self.reviews.active.from_file)
        {
            content = content.child(div().px_3().child(format!(
                "File: {} accepted candidates · {} file diagnostics (including rejected records)",
                parsed.records,
                parsed.diagnostics.len()
            )));
        }
        if let Some(preview) = &self.reviews.active.preview {
            let row = self
                .reviews
                .active
                .row
                .min(preview.candidates.len().saturating_sub(1));
            content = content.child(
                div()
                    .p_3()
                    .flex()
                    .gap_2()
                    .child(
                        button(
                            "create-valid",
                            "Choose Create for eligible rows in THIS preview",
                            !busy,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.locked() {
                                this.reviews.active.choose_valid_creates();
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        primary_button(
                            "commit",
                            "Commit reviewed batch",
                            !busy && self.reviews.active.commit().is_some(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.commit_review(cx))),
                    ),
            );
            content = content.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(px(430.))
                            .px_3()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .child(line(format!(
                                "Preview rows {}–{} (at most 100)",
                                self.reviews.active.batch_start + 1,
                                self.reviews.active.batch_start + preview.candidates.len()
                            )))
                            .child(
                                uniform_list(
                                    "import-rows",
                                    preview.candidates.len(),
                                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                                        range
                                            .map(|index| {
                                                let c = &this
                                                    .reviews
                                                    .active
                                                    .preview
                                                    .as_ref()
                                                    .expect("review")
                                                    .candidates[index];
                                                let decision =
                                                    match &this.reviews.active.decisions[index] {
                                                        None => "Choose a decision",
                                                        Some(ImportAction::Create) => "Create",
                                                        Some(ImportAction::Merge { .. }) => "Merge",
                                                        Some(ImportAction::Skip) => "Skip",
                                                    };
                                                let has_error =
                                                    c.diagnostics.iter().any(|d| d.error);
                                                let current = this.reviews.active.row == index;
                                                list_item(
                                                    ("review-row", index),
                                                    format!(
                                                        "{} {} · {} · {}",
                                                        index + 1,
                                                        if has_error { "ERROR" } else { "" },
                                                        decision,
                                                        c.draft.title.replace(['\r', '\n'], " ")
                                                    ),
                                                    current,
                                                )
                                                .h(px(36.))
                                                .flex()
                                                .items_center()
                                                .when(has_error, |el| {
                                                    el.text_color(rgb(tok().danger))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.reviews.active.row = index;
                                                    this.merge_target = 0;
                                                    this.merge_fields.clear();
                                                    cx.notify();
                                                }))
                                            })
                                            .collect()
                                    }),
                                )
                                .flex_1()
                                .min_h_0(),
                            ),
                    )
                    .child(
                        div()
                            .id("candidate-review")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .p_3()
                            .child(self.candidate_review(row, cx)),
                    ),
            );
        } else if self.reviews.active.from_file
            && self.reviews.active.batch_start < self.reviews.active.total
        {
            content = content.child(
                button(
                    "next-preview",
                    format!(
                        "Preview next {} candidates",
                        self.batch_size
                            .min(self.reviews.active.total - self.reviews.active.batch_start)
                    ),
                    !busy,
                )
                .m_3()
                .on_click(cx.listener(|this, _, _, cx| this.preview_next(cx))),
            );
        } else {
            content = content.child(div().p_4().child(if busy {
                "Working on worker…"
            } else {
                "No pending preview. Review the report or choose another import."
            }));
        }
        content
    }
    fn candidate_review(&self, row: usize, cx: &mut Context<Self>) -> Div {
        let Some(preview) = &self.reviews.active.preview else {
            return div();
        };
        let Some(candidate) = preview.candidates.get(row) else {
            return div();
        };
        let enabled = !self.locked();
        let valid = !candidate.diagnostics.iter().any(|d| d.error);
        let mut result = div()
            .child(line(format!(
                "Candidate {} · source {} line {:?}",
                row + 1,
                candidate.draft.source.adapter,
                candidate.draft.source.row
            )))
            .child(line(format!("Normalized title: {}", candidate.draft.title)))
            .children(
                crate::details::FIELDS
                    .iter()
                    .zip(crate::details::values(&candidate.draft))
                    .map(|(label, value)| line(format!("{label}: {value}"))),
            )
            .children(
                candidate
                    .draft
                    .external_ids
                    .iter()
                    .map(|id| line(format!("Identifier {}: {}", id.namespace, id.value))),
            )
            .children(preview.warnings.iter().cloned().map(line))
            .children(candidate.diagnostics.iter().map(|d| {
                line(format!(
                    "{} {}: {}",
                    if d.error { "ERROR" } else { "Warning" },
                    d.field,
                    d.message
                ))
            }))
            .child(line(format!(
                "Same-batch exact candidates: {:?}",
                candidate.batch_matches
            )))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button(
                            "choose-create",
                            "Create",
                            enabled
                                && valid
                                && !candidate.matches.iter().any(|m| m.kind.exact())
                                && candidate.batch_matches.is_empty(),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.locked() {
                                this.reviews.active.choose(row, ImportAction::Create);
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        button("choose-skip", "Explicit Skip", enabled).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if !this.locked() {
                                    this.reviews.active.choose(row, ImportAction::Skip);
                                    cx.notify();
                                }
                            },
                        )),
                    ),
            );
        for (index, duplicate) in candidate.matches.iter().enumerate() {
            result = result.child(
                div()
                    .mt_3()
                    .p_3()
                    .bg(rgb(tok().merge_bg))
                    .child(
                        button(
                            ("merge-target", index),
                            format!(
                                "Select merge target {}: {} ({:?}){}",
                                index + 1,
                                duplicate.existing.title,
                                duplicate.kind,
                                if duplicate.existing.deleted_at.is_some() {
                                    " — in Trash; restore separately"
                                } else {
                                    ""
                                }
                            ),
                            enabled,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.merge_target = index;
                            this.merge_fields.clear();
                            cx.notify();
                        })),
                    )
                    .children(duplicate.differences.iter().enumerate().map(|(n, diff)| {
                        let field = diff.field.clone();
                        let active = self.merge_target == index;
                        icon_button(
                            ("diff", index * 64 + n),
                            crate::ui::icons::checkbox(
                                active && self.merge_fields.contains(&field),
                            ),
                            format!(
                                "{}\nBEFORE: {}\nAFTER: {}",
                                diff.field, diff.before, diff.after
                            ),
                            enabled && active,
                        )
                        .w_full()
                        .bg(rgb(if active && self.merge_fields.contains(&field) {
                            tok().merge_field_active
                        } else {
                            tok().merge_field
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.merge_target != index || this.locked() {
                                return;
                            }
                            if let Some(i) = this.merge_fields.iter().position(|f| f == &field) {
                                this.merge_fields.remove(i);
                            } else {
                                this.merge_fields.push(field.clone());
                            }
                            cx.notify();
                        }))
                    }))
                    .child(
                        button(
                            ("choose-merge", index),
                            "Choose Merge with checked fields (unchecked fields retained)",
                            enabled
                                && valid
                                && self.merge_target == index
                                && duplicate.existing.deleted_at.is_none(),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.locked() && this.merge_target == index {
                                this.reviews.active.choose(
                                    row,
                                    ImportAction::Merge {
                                        match_index: index,
                                        fields: this.merge_fields.clone(),
                                    },
                                );
                                cx.notify();
                            }
                        })),
                    ),
            );
        }
        result
    }
}
