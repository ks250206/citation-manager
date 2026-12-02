//! #17 PDF viewer: continuous pages, zoom/fit/rotate, page jump, bounded render cache with
//! cancellation, and character-based text selection. #94 (M6-11) it draws in the active PDF
//! tab (it was the Inspector's PDF view before): one viewer for the active PDF tab only, built
//! from that tab's saved view (page, zoom, rotation, page history) and saved back into the tab
//! when the tab is left, so inactive PDF tabs keep state and no pages.
use super::annotations_ui::page_of;
use super::*;
use crate::annotations::{MARKER_H, MARKER_W, is_marker, marker_origin, placement, quads_of};
use crate::pdf_viewer::{
    self, BusyBackoff, PageImage, RenderCache, RenderKey, TextPos, ZoomMode, capped_zoom, hit_char,
    layout_scale, page_offsets, page_range, render_zoom, rescale_offset, rotate, rotate_rgba,
    rotated_points, selected_text, step_zoom, visible_pages, wanted_pages,
};
use cm_protocol::annotations::{
    Annotation, AnnotationId, AnnotationKind, AnnotationPatch, NewAnnotation,
};
use std::collections::BTreeMap;

/// Concurrent page renders; the PDF worker itself is serial, so more only queues.
const MAX_IN_FLIGHT: usize = 3;
/// Pointer travel (px) above which a press is a drag, not a click.
const CLICK_SLOP: f32 = 3.0;
/// #94 room kept for the floating selection toolbar (four labelled buttons) so it is never
/// cut off at the right edge of the pages.
const FLOAT_TOOLBAR_WIDTH: f32 = 400.0;

pub(super) struct Viewer {
    attachment: AttachmentId,
    /// #94 the PDF tab this viewer draws (two tabs on one PDF have one viewer each in turn).
    tab: crate::shell::TabId,
    /// #94 the tab's own page history (Back / Forward inside the document).
    history: crate::shell::pdf::PageHistory,
    /// #94 the tab's saved page, applied once the page count is known (not a history step).
    restore_page: Option<u32>,
    /// #94 the render that also asks for the document outline (one per document and session;
    /// asked again if that render is cancelled or fails).
    outline_key: Option<RenderKey>,
    page_count: Option<u32>,
    /// Crop box and the page's own rotation, from the first render of each page.
    geometry: HashMap<u32, (Rect, Rotation)>,
    chars: HashMap<u32, Vec<PageChar>>,
    labels: HashMap<u32, Option<String>>,
    has_text: HashMap<u32, bool>,
    failures: HashMap<u32, RenderFailure>,
    document_failure: Option<RenderFailure>,
    mode: ZoomMode,
    turns: u8,
    cache: RenderCache<PageImage<Arc<RenderImage>>>,
    /// Request serial + cancellation per key; a reply applies only if its serial matches,
    /// so a late reply for a cancelled request cannot consume a newer request's slot.
    in_flight: HashMap<RenderKey, (u64, Cancellation)>,
    /// `Busy` replies wait out their retry delay instead of being resubmitted every frame.
    busy: BusyBackoff,
    serial: u64,
    scroll: ScrollHandle,
    anchor: Option<TextPos>,
    head: Option<TextPos>,
    dragging: bool,
    /// Where the left button went down, and whether the pointer has since moved beyond the
    /// click slop: a press without a drag is a click (selects an annotation on mouse-up).
    press: Option<Point<Pixels>>,
    dragged: bool,
    /// Last computed layout inputs, used by event handlers between renders.
    scale: f32,
    device_scale: f32,
    /// Pane size the last layout used; a change (first layout, resize, reading mode)
    /// schedules one more frame so zoom and visible pages follow the real size.
    measured: (f32, f32),
}

impl Viewer {
    fn new(
        attachment: AttachmentId,
        tab: crate::shell::TabId,
        view: crate::shell::pdf::PdfView,
    ) -> Self {
        use crate::shell::pdf::PdfZoom;
        let mode = match view.zoom {
            PdfZoom::FitWidth => ZoomMode::FitWidth,
            PdfZoom::FitPage => ZoomMode::FitPage,
            PdfZoom::Percent(_) => ZoomMode::Scale(view.zoom.scale().unwrap_or(1.0)),
        };
        Self {
            attachment,
            tab,
            history: view.history,
            restore_page: (view.page > 0).then_some(view.page),
            outline_key: None,
            page_count: None,
            geometry: HashMap::new(),
            chars: HashMap::new(),
            labels: HashMap::new(),
            has_text: HashMap::new(),
            failures: HashMap::new(),
            document_failure: None,
            mode,
            turns: view.turns % 4,
            cache: RenderCache::default(),
            in_flight: HashMap::new(),
            busy: BusyBackoff::default(),
            serial: 0,
            scroll: ScrollHandle::new(),
            anchor: None,
            head: None,
            dragging: false,
            press: None,
            dragged: false,
            scale: 1.0,
            device_scale: 1.0,
            measured: (0.0, 0.0),
        }
    }
    fn cancel_all(&mut self) {
        for (_, (_, cancel)) in self.in_flight.drain() {
            cancel.cancel();
        }
    }
    /// Zoom/rotation/fit changed: earlier per-page failures (e.g. too large) may now succeed.
    fn reset_attempts(&mut self) {
        self.cancel_all();
        self.failures.clear();
        self.busy.clear();
    }
    /// Size of a page in points after its own and the user's rotation.
    fn page_points(&self, page: u32) -> Option<(f32, f32)> {
        self.geometry
            .get(&page)
            .map(|(crop, r)| rotated_points(*crop, rotate(*r, self.turns)))
    }
    fn sizes(&self) -> HashMap<u32, (f32, f32)> {
        self.geometry
            .keys()
            .filter_map(|p| self.page_points(*p).map(|s| (*p, s)))
            .collect()
    }
    fn pane(&self) -> (f32, f32) {
        let b = self.scroll.bounds();
        (f32::from(b.size.width), f32::from(b.size.height))
    }
    fn layout(&self) -> Vec<(f32, f32)> {
        page_offsets(self.page_count.unwrap_or(1), &self.sizes(), self.scale)
    }
    /// Page under a window position and the point in that page's display space.
    fn locate(&self, position: Point<Pixels>) -> Option<(u32, pdf_viewer::Point)> {
        let bounds = self.scroll.bounds();
        let offset = self.scroll.offset();
        let (pane_w, _) = self.pane();
        let y = f32::from(position.y - bounds.origin.y - offset.y);
        let layout = self.layout();
        let page = layout
            .iter()
            .position(|(top, h)| y >= *top && y <= top + h)? as u32;
        let (w, _) = self.page_points(page)?;
        let page_w = w * self.scale;
        let left = ((pane_w - page_w) / 2.0).max(0.0);
        let x = f32::from(position.x - bounds.origin.x - offset.x) - left;
        Some((
            page,
            pdf_viewer::Point {
                x,
                y: y - layout[page as usize].0,
            },
        ))
    }
    fn caret_at(&self, position: Point<Pixels>) -> Option<TextPos> {
        let (page, p) = self.locate(position)?;
        let (crop, r) = *self.geometry.get(&page)?;
        let vp = pdf_viewer::viewport(crop, rotate(r, self.turns), self.scale)?;
        let pdf = vp.hit_test(p)?;
        let chars = self.chars.get(&page)?;
        hit_char(chars, pdf).map(|index| TextPos { page, index })
    }
    /// One highlight per page touched by the current selection.
    fn selection_annotations(&self, color: &str) -> Vec<NewAnnotation> {
        let (Some(a), Some(b)) = (self.anchor, self.head) else {
            return vec![];
        };
        let (start, end) = pdf_viewer::ordered(a, b);
        (start.page..=end.page)
            .filter_map(|page| {
                let chars = self.chars.get(&page)?;
                let range = page_range(page, chars.len(), a, b)?;
                crate::annotations::highlight(
                    self.attachment,
                    page,
                    self.labels.get(&page).cloned().flatten(),
                    chars,
                    *range.start(),
                    *range.end(),
                    color,
                )
            })
            .collect()
    }
    /// Topmost annotation under a window position: note markers (drawn last) first, then
    /// highlights in reverse drawing order.
    fn annotation_at<'a>(
        &self,
        annotations: impl Iterator<Item = &'a Annotation>,
        position: Point<Pixels>,
    ) -> Option<AnnotationId> {
        let (page, display) = self.locate(position)?;
        let (crop, r) = *self.geometry.get(&page)?;
        let vp = pdf_viewer::viewport(crop, rotate(r, self.turns), self.scale)?;
        let on_page: Vec<&Annotation> = annotations.filter(|a| page_of(a) == Some(page)).collect();
        crate::annotations::annotation_at(vp, &on_page, display)
    }
    fn selection_text(&self) -> Option<String> {
        let (a, b) = (self.anchor?, self.head?);
        let pages: BTreeMap<u32, &[PageChar]> =
            self.chars.iter().map(|(p, c)| (*p, c.as_slice())).collect();
        let text = selected_text(&pages, a, b);
        (!text.is_empty()).then_some(text)
    }
    pub(super) fn attachment_id(&self) -> AttachmentId {
        self.attachment
    }
    /// #94 (PR #121 review) the page history has a page on each side (for availability).
    pub(super) fn history_sides(&self) -> (bool, bool) {
        (self.history.can_go_back(), self.history.can_go_forward())
    }
    pub(super) fn tab_id(&self) -> crate::shell::TabId {
        self.tab
    }
    /// #94 what the tab keeps while it is not shown. A saved page that was not applied yet
    /// (the document had not loaded) is kept as it was, never replaced by page 1.
    pub(super) fn view(&self) -> crate::shell::pdf::PdfView {
        use crate::shell::pdf::{PdfView, PdfZoom};
        PdfView {
            page: self.shown_page(),
            zoom: match self.mode {
                ZoomMode::FitWidth => PdfZoom::FitWidth,
                ZoomMode::FitPage => PdfZoom::FitPage,
                ZoomMode::Scale(s) => PdfZoom::from_scale(s),
            },
            turns: self.turns,
            history: self.history.clone(),
        }
    }
    /// #94 a jump that Back can undo (outline, page field, first / last page, hits, find,
    /// annotations, links). Paging and scrolling use `jump` / `scroll_by` and are not steps.
    pub(super) fn jump_recorded(&mut self, page: u32) {
        let from = self.shown_page();
        let target = self.clamp_page(page);
        self.history.record(from, target);
        self.jump(target);
    }
    /// #94 Back (or Forward) in this tab's page history; `false` when there is nothing.
    pub(super) fn history_step(&mut self, forward: bool) -> bool {
        let visible = self.current_page();
        let page = self
            .history
            .step_from(forward, &mut self.restore_page, visible);
        // Not laid out yet: `jump` defers the page like a restored one.
        page.inspect(|&page| self.jump(page)).is_some()
    }
    /// #94 (PR #121 review) Next / Previous Page (toolbar, keys, vim J / K, palette): from the
    /// page shown, deferred too while the pages are not laid out; not a history step.
    pub(super) fn turn(&mut self, forward: bool) {
        self.jump(crate::shell::pdf::turn_target(self.shown_page(), forward));
    }
    /// The page count once the first page's geometry is known too: the saved / deferred page
    /// is applied then (see `viewer_panel`); until then page moves replace it.
    fn laid_out(&self) -> Option<u32> {
        self.page_count.filter(|_| self.geometry.contains_key(&0))
    }
    fn clamp_page(&self, page: u32) -> u32 {
        self.page_count
            .map_or(page, |count| page.min(count.saturating_sub(1)))
    }
    /// #107 the selected text as the Action Context sees it (first / last character).
    pub(super) fn text_span(&self) -> Option<crate::commands::TextSpan> {
        let (start, end) = pdf_viewer::ordered(self.anchor?, self.head?);
        Some(crate::commands::TextSpan {
            start: (start.page, u32::try_from(start.index).unwrap_or(u32::MAX)),
            end: (end.page, u32::try_from(end.index).unwrap_or(u32::MAX)),
        })
    }
    pub(super) fn scroll_by(&mut self, dy: f32) {
        let offset = self.scroll.offset();
        self.scroll
            .set_offset(point(offset.x, px((f32::from(offset.y) - dy).min(0.0))));
    }
    /// Jump to a page (clamped to the document). Every page move goes through here: before
    /// the pages are laid out, or while a deferred page waits, it replaces the deferred page
    /// (PR #121 review: it used to be lost to the saved page).
    pub(super) fn jump(&mut self, page: u32) {
        let page = self.clamp_page(page);
        let count = self.page_count;
        if let Some(target) = crate::shell::pdf::move_page(&mut self.restore_page, count, page) {
            self.scroll_to_page(target);
            crate::frame_timing::begin(crate::frame_timing::Span::PageTurn, Some(target));
        }
    }
    fn scroll_to_page(&mut self, page: u32) {
        let page = page.min(self.page_count.unwrap_or(1).saturating_sub(1));
        if let Some((top, _)) = self.layout().get(page as usize) {
            let x = self.scroll.offset().x;
            self.scroll
                .set_offset(point(x, px(-(top - pdf_viewer::PAGE_GAP).max(0.0))));
        }
    }
    /// Page label PDFium reported for a rendered page, if any.
    pub(super) fn page_label(&self, page: u32) -> Option<String> {
        self.labels.get(&page).cloned().flatten()
    }
    /// #94 (PR #121 review) the page the tab shows for anything that names it (links, notes,
    /// the page counter, the sidebar filter): the saved page while it is not laid out yet, else
    /// the page in view. `current_page` alone reads 0 before the first render.
    pub(super) fn shown_page(&self) -> u32 {
        self.restore_page.unwrap_or_else(|| self.current_page())
    }
    pub(super) fn current_page(&self) -> u32 {
        let (_, h) = self.pane();
        let top = -f32::from(self.scroll.offset().y);
        let visible = visible_pages(&self.layout(), top + h * 0.3, 1.0);
        visible.start
    }
}

/// GPUI images are BGRA; the worker returns straight RGBA. Converted in place: the buffer
/// received from the daemon becomes the image without another copy.
fn to_render_image(width: u32, height: u32, mut bgra: Vec<u8>) -> Option<Arc<RenderImage>> {
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Pixel-less stand-in for a page image the GPU atlas already holds: same image id, so
/// drawing finds the existing texture and `drop_image` releases it (#85). It is never
/// uploaded itself, because its texture outlives it only while the page stays cached.
fn texture_only(image: &Arc<RenderImage>) -> Arc<RenderImage> {
    let mut stand_in = RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]);
    stand_in.id = image.id;
    Arc::new(stand_in)
}

/// Draws a cached page from its texture, uploading the pixels on the first draw, and
/// records that the GPU now holds them so the CPU copy can be released.
fn page_canvas(page: &PageImage<Arc<RenderImage>>, width: f32, height: f32) -> AnyElement {
    let image = page.image().clone();
    let uploaded = page.upload_flag();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                return;
            }
            // Same call as `img()` with ObjectFit::Fill; on success the atlas has the tile
            // (and its own copy of the pixels, uploaded before the next frame).
            if window
                .paint_image(bounds, bounds, Corners::default(), image, 0, false)
                .is_ok()
            {
                uploaded.set(true);
            }
        },
    )
    .w(px(width))
    .h(px(height))
    .into_any_element()
}

impl LibraryView {
    /// #94 keep the viewer in step with the active tab: a viewer for the active PDF tab
    /// (built from the tab's saved view), none otherwise. The viewer that goes saves its view
    /// into its tab and gives its page images back (their textures are released from the
    /// message pump), so inactive PDF tabs hold state only.
    pub(super) fn sync_viewer(&mut self) {
        let wanted = self.active_pdf();
        match (&mut self.viewer, wanted) {
            (Some(v), Some((tab, pdf))) if v.tab == tab && v.attachment == pdf.attachment => {}
            (viewer, wanted) => {
                let wanted_attachment = wanted.map(|(_, pdf)| pdf.attachment);
                let wanted_tab = wanted.map(|(tab, _)| tab);
                // PR #121 review: a find belongs to its tab, not to every tab on the document.
                if self.find.attachment.is_some()
                    && (self.find.attachment != wanted_attachment || self.find.tab != wanted_tab)
                {
                    self.find.tab = None;
                    self.find.generation += 1;
                    self.find.query.clear();
                    self.find.pages.clear();
                    self.find.current = 0;
                    self.find.status.clear();
                    self.find.attachment = None;
                    self.find.loaded_only = false;
                }
                // PR #121 review: a jump for a tab that is not the one shown now goes into that
                // tab's saved view (after the viewer that goes has saved its own, below).
                let parked = self
                    .pending_jump
                    .filter(|j| Some(j.tab) != wanted_tab)
                    .inspect(|_| self.pending_jump = None);
                if let Some(mut old) = viewer.take() {
                    old.cancel_all();
                    // The tab keeps where it was (only if it still shows that PDF).
                    let view = old.view();
                    if let Some(t) = self.shell.workspace.tab(old.tab)
                        && t.object.kind() == crate::shell::Kind::Pdf
                    {
                        let mut tab_view = t.view.clone();
                        tab_view.pdf = Some(view);
                        let _ = self.shell.workspace.set_view(old.tab, tab_view);
                    }
                    self.retired_images
                        .extend(old.cache.drain().into_iter().map(PageImage::into_image));
                }
                if let Some(jump) = parked
                    && let Some(t) = self.shell.workspace.tab(jump.tab)
                    && matches!(&t.object, crate::shell::ObjectRef::Pdf(p) if p.attachment == jump.attachment)
                {
                    let mut tab_view = t.view.clone();
                    tab_view
                        .pdf
                        .get_or_insert_with(Default::default)
                        .jump(jump.page);
                    let _ = self.shell.workspace.set_view(jump.tab, tab_view);
                }
                *viewer = wanted.map(|(tab, pdf)| {
                    let view = self
                        .shell
                        .workspace
                        .tab(tab)
                        .and_then(|t| t.view.pdf.clone())
                        .unwrap_or_default();
                    Viewer::new(pdf.attachment, tab, view)
                });
                if viewer.is_some() {
                    crate::frame_timing::begin(crate::frame_timing::Span::PdfFirstPage, None);
                }
            }
        }
    }
    /// #94 save the active PDF tab's view into the tab now (before a session save or a tab
    /// change), without dropping the viewer.
    pub(super) fn capture_pdf_view(&mut self) {
        let Some(v) = &self.viewer else { return };
        let (tab, view) = (v.tab, v.view());
        if let Some(t) = self.shell.workspace.tab(tab)
            && t.object.kind() == crate::shell::Kind::Pdf
        {
            let mut tab_view = t.view.clone();
            tab_view.pdf = Some(view);
            let _ = self.shell.workspace.set_view(tab, tab_view);
        }
    }
    /// Runs from the message pump, outside any window update: frees the CPU pixels of pages
    /// the GPU already holds and releases the textures of pages that left the cache. (Inside
    /// a window update `drop_image(_, None)` cannot reach the window being updated, so the
    /// texture would stay in its atlas.)
    pub(super) fn release_page_memory(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = &mut self.viewer {
            v.cache.release_uploaded(texture_only);
        }
        for image in self.retired_images.drain(..) {
            cx.drop_image(image, None);
        }
    }
    /// Request the visible pages (± prefetch) that are not cached at the current zoom and
    /// cancel renders that scrolled out of range.
    fn schedule_renders(&mut self) {
        let need_outline = self
            .viewer
            .as_ref()
            .is_some_and(|v| !self.shell.pdf.outlines.contains_key(&v.attachment));
        let Some(v) = &mut self.viewer else { return };
        if v.document_failure.is_some() {
            return;
        }
        let count = v.page_count.unwrap_or(1);
        let (pane_w, pane_h) = v.pane();
        // Before the first layout the pane has no size; assume a screenful so page 1 loads.
        let pane_h = if pane_h < 1.0 { 800.0 } else { pane_h };
        // Fit modes use the first page so the zoom does not jump while paging through
        // documents that mix page sizes/orientations.
        let (old_scale, old_layout) = (v.scale, v.layout());
        v.scale = layout_scale(v.mode, v.page_points(0), (pane_w, pane_h), v.scale);
        if (v.scale - old_scale).abs() > f32::EPSILON && v.page_count.is_some() {
            // The pane changed width (Expand, returning to the PDF tab at another size):
            // keep the same page position in view instead of a stale pixel offset.
            let top = rescale_offset(&old_layout, &v.layout(), -f32::from(v.scroll.offset().y));
            let x = v.scroll.offset().x;
            v.scroll.set_offset(point(x, px(-top)));
        }
        let base_zoom = render_zoom(v.scale, v.device_scale);
        let top = -f32::from(v.scroll.offset().y);
        let visible = visible_pages(&v.layout(), top, pane_h.max(1.0));
        let wanted: Vec<RenderKey> = wanted_pages(visible, count)
            .into_iter()
            .filter(|p| !v.failures.contains_key(p))
            .map(|p| {
                let size = v.page_points(p).unwrap_or((612.0, 792.0));
                RenderKey::new(v.attachment, p, capped_zoom(base_zoom, size))
            })
            .collect();
        // Refresh recency only for the working set, least important first, so visible pages
        // end up most recent and offscreen pages are the ones evicted.
        for key in wanted.iter().rev() {
            v.cache.get(key);
        }
        let now = std::time::Instant::now();
        v.busy.prune(now);
        v.in_flight.retain(|key, (_, cancel)| {
            let keep = wanted.contains(key);
            if !keep {
                cancel.cancel();
            }
            keep
        });
        // #94 the outline request went with a render that is no longer in flight: ask again.
        if v.outline_key.is_some_and(|k| !v.in_flight.contains_key(&k)) {
            v.outline_key = None;
        }
        for key in wanted {
            if v.in_flight.len() >= MAX_IN_FLIGHT {
                break;
            }
            if v.cache.contains(&key)
                || v.in_flight.contains_key(&key)
                || v.busy.is_deferred(&key, now)
            {
                continue;
            }
            let cancel = Cancellation::default();
            let sender = self.sender.clone();
            v.serial += 1;
            let serial = v.serial;
            // #94 the first render of a document also reads its outline.
            let outline = need_outline && v.outline_key.is_none();
            let request = RenderRequest {
                attachment: key.attachment,
                page: key.page,
                zoom: key.zoom_milli as f32 / 1000.0,
                cancel: cancel.clone(),
                outline,
            };
            let sent = self.client.pdf(
                PdfRequest::Render(request),
                Box::new(|_| {}),
                Box::new(move |result| {
                    let _ = sender.send(Message {
                        lane: Lane::Pdf,
                        ticket: 0,
                        event: Event::Render(key, serial, result),
                    });
                }),
            );
            if sent.is_ok() {
                v.in_flight.insert(key, (serial, cancel));
                if outline {
                    v.outline_key = Some(key);
                }
            }
        }
    }
    pub(super) fn render_reply(
        &mut self,
        key: RenderKey,
        serial: u64,
        result: Result<PdfReply, ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let Some(v) = &mut self.viewer else {
            return;
        };
        // Replies for another document, or renders cancelled since, are dropped.
        if v.attachment != key.attachment || v.in_flight.get(&key).map(|(s, _)| *s) != Some(serial)
        {
            return;
        }
        v.in_flight.remove(&key);
        let outline_reply = v.outline_key == Some(key);
        if outline_reply {
            v.outline_key = None;
        }
        // #94 the outline that came with this page (kept per document for this session).
        if let Ok(PdfReply::Page(Ok(page))) = &result
            && let Some(items) = &page.outline
        {
            let rows = items
                .iter()
                .map(|i| crate::shell::pdf::OutlineRow {
                    title: if i.title.is_empty() {
                        "(untitled)".into()
                    } else {
                        i.title.clone()
                    },
                    depth: i.depth,
                    page: i.page,
                })
                .collect();
            self.shell.pdf.outlines.insert(key.attachment, rows);
        }
        let Some(v) = &mut self.viewer else {
            return;
        };
        match result {
            Ok(PdfReply::Page(Ok(page))) => {
                v.page_count = Some(page.page_count.max(1));
                v.geometry.insert(page.page, (page.crop, page.rotation));
                v.has_text.insert(page.page, page.has_text);
                v.labels.insert(page.page, page.label.clone());
                v.chars.insert(page.page, page.chars);
                v.failures.remove(&page.page);
                // The reader thread handed over the only reference: take the buffer as is.
                let rgba = Arc::try_unwrap(page.rgba).unwrap_or_else(|shared| (*shared).clone());
                let (w, h, rgba) = rotate_rgba(page.width, page.height, rgba, v.turns);
                let bytes = rgba.len();
                match to_render_image(w, h, rgba) {
                    Some(image) => {
                        let evicted = v.cache.insert(key, PageImage::new(image), bytes);
                        self.retired_images
                            .extend(evicted.into_iter().map(PageImage::into_image));
                    }
                    None => {
                        v.failures.insert(
                            key.page,
                            RenderFailure::Other("Could not decode page".into()),
                        );
                    }
                }
            }
            Ok(PdfReply::Page(Err(RenderFailure::Cancelled))) => {}
            Ok(PdfReply::Page(Err(RenderFailure::Busy))) => {
                // Transient: try again shortly instead of recording a failure. Until the
                // deadline, repaints (including the notify below) skip this key.
                v.busy.defer(key, std::time::Instant::now());
                cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(pdf_viewer::BUSY_RETRY).await;
                    let _ = view.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
            Ok(PdfReply::Page(Err(failure))) => {
                // Only document-level problems replace the page column; size or page errors
                // stay on their page and are retried after zoom/rotation changes.
                let whole_document = matches!(
                    failure,
                    RenderFailure::Encrypted
                        | RenderFailure::Damaged
                        | RenderFailure::MissingOrCorrupt
                        | RenderFailure::RuntimeUnavailable(_)
                );
                if whole_document {
                    v.document_failure = Some(failure);
                } else {
                    v.failures.insert(key.page, failure);
                }
            }
            Ok(_) => {}
            Err(e) => {
                v.failures.insert(
                    key.page,
                    RenderFailure::Other(format!("Render failed: {e}")),
                );
            }
        }
        cx.notify();
    }
    fn viewer_zoom(&mut self, mode: ZoomMode, cx: &mut Context<Self>) {
        if let Some(v) = &mut self.viewer {
            // A deferred page stays deferred (applied with the new scale once laid out).
            let page = v.restore_page.is_none().then(|| v.current_page());
            v.mode = mode;
            v.reset_attempts();
            v.scale = layout_scale(mode, v.page_points(0), v.pane(), v.scale);
            if let Some(page) = page {
                v.scroll_to_page(page);
            }
        }
        cx.notify();
    }
    fn viewer_rotate(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = &mut self.viewer {
            let page = v.restore_page.is_none().then(|| v.current_page());
            v.turns = (v.turns + 1) % 4;
            v.reset_attempts();
            // Bitmaps are rotated client-side; drop them so pages re-render rotated.
            self.retired_images
                .extend(v.cache.drain().into_iter().map(PageImage::into_image));
            if let Some(page) = page {
                v.scroll_to_page(page);
            }
        }
        cx.notify();
    }
    /// Next / Previous Page from the toolbar, the keys and the palette (see `Viewer::turn`).
    pub(super) fn viewer_turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(v) = &mut self.viewer {
            v.turn(forward);
            if v.restore_page.is_some() {
                // The deferred page is what a tab left now keeps.
                self.session_changed();
            }
        }
        cx.notify();
    }
    pub(super) fn viewer_copy(&mut self, cx: &mut Context<Self>) {
        let text = self.viewer.as_ref().and_then(Viewer::selection_text);
        match text {
            Some(text) => {
                let chars = text.chars().count();
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                let text = format!("Copied {chars} characters from the PDF");
                self.toast(ToastKind::Success, text.clone(), None, cx);
                self.status(text, false, cx);
            }
            None => self.status("Select text on a page first (drag across it)", false, cx),
        }
    }
    fn page_input_submitted(&mut self, cx: &mut Context<Self>) {
        let text = self.page_input.read(cx).content.trim().to_owned();
        match text.parse::<u32>() {
            // #94 a typed page is a jump Back can undo.
            Ok(n) if n >= 1 => {
                self.viewer_jump_recorded(n - 1, cx);
                self.page_input
                    .update(cx, |f, cx| f.set_text(String::new(), cx));
            }
            _ => self.status("Enter a page number", true, cx),
        }
    }
    pub(super) fn subscribe_viewer_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(
            &self.page_input,
            window,
            |this, _, _: &text_input::Submitted, _, cx| this.page_input_submitted(cx),
        )
        .detach();
    }
    pub(super) fn viewer_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.sync_viewer();
        let mut jumped = false;
        if let Some(v) = &mut self.viewer {
            v.device_scale = window.scale_factor();
            let pane = v.pane();
            if pane != v.measured {
                v.measured = pane;
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
            // #94 the tab's saved page first (not a history step), once the document's page
            // count and first page are known; then a requested jump (a hit, a find match, an
            // annotation, a link), which Back can undo.
            if v.laid_out().is_some()
                && let Some(page) = v.restore_page
            {
                v.scroll_to_page(page);
                v.restore_page = None;
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
            if let Some(jump) = self.pending_jump
                && jump.applies_to(v.tab, v.attachment)
                && v.page_count.is_some()
            {
                v.jump_recorded(jump.page);
                self.pending_jump = None;
                jumped = true;
                // The page counter and toolbar were computed from the old offset; repaint once.
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
        }
        if jumped {
            self.session_changed();
        }
        self.schedule_renders();
        let Some((has_selection, current_page, attachment)) = self
            .viewer
            .as_ref()
            .map(|v| (v.anchor.zip(v.head).is_some(), v.shown_page(), v.attachment))
        else {
            return div()
                .p_3()
                .child(hint("Select an attachment above to view it."))
                .into_any_element();
        };
        let annotation_bars = self.annotation_bars(has_selection, current_page, attachment, cx);
        // #94 the outline beside the pages and the toolbar that floats at a text selection.
        let outline = self.outline_panel(attachment, current_page, cx);
        let floating = has_selection.then(|| self.floating_toolbar(cx));
        let focus = self.focus_mode();
        let outline_open = self.shell.pdf.outline_open;
        let marks_src: Vec<cm_protocol::annotations::Annotation> =
            self.ann.for_attachment(attachment).cloned().collect();
        let selected_ann = self.ann.selected;
        let find_query = (self.find.attachment == Some(attachment) && !self.find.query.is_empty())
            .then(|| self.find.query.clone());
        let find_current_page = self
            .find
            .pages
            .get(self.find.current)
            .map(|(page, _)| *page);
        let find_bar = self.find.open.then(|| self.find_bar(cx));
        let Some(v) = &mut self.viewer else {
            return div()
                .p_3()
                .child(hint("Select an attachment above to view it."))
                .into_any_element();
        };
        let count = v.page_count;
        let scale = v.scale;
        let current = v.shown_page();
        let zoom = render_zoom(scale, v.device_scale);
        let layout = v.layout();
        let (pane_w, _) = v.pane();
        let selection = v.anchor.zip(v.head);
        // #94 the tab's page history and the workspace toggles.
        let (can_back, can_forward) = (v.history.can_go_back(), v.history.can_go_forward());
        let back_to = v.history.back_pages().next();
        let forward_to = v.history.forward_pages().next();
        let dragging = v.dragging;
        // #94 where the floating annotation toolbar goes: under the selection's last
        // character (display space of the page canvas), once the drag has ended.
        let float_at = selection.filter(|_| !dragging).and_then(|(a, b)| {
            let (_, end) = pdf_viewer::ordered(a, b);
            let (crop, r) = v.geometry.get(&end.page)?;
            let vp = pdf_viewer::viewport(*crop, rotate(*r, v.turns), scale)?;
            let c = v.chars.get(&end.page)?.get(end.index)?;
            let q = vp.quad_to_display(c.quad).bounds();
            let (top, _) = *layout.get(end.page as usize)?;
            let width = v.page_points(end.page).map_or(0.0, |(w, _)| w * scale);
            let left = ((pane_w - width) / 2.0).max(0.0);
            Some((left + q.left, top + q.bottom.max(q.top) + 6.0))
        });
        let toolbar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(rgb(tok().border))
            .bg(rgb(tok().surface_alt))
            .child(
                Button::new("pdf-prev", "‹")
                    .aria_label("Previous page")
                    .enabled(current > 0)
                    .tip(Tip::command(crate::commands::pdf_ids::PREVIOUS_PAGE))
                    .build()
                    .on_click(cx.listener(move |this, _, _, cx| this.viewer_turn(false, cx))),
            )
            .child(div().w(px(56.)).child(self.page_input.clone()))
            .child(hint(format!(
                "{} / {}",
                current + 1,
                count.map_or("…".into(), |c| c.to_string())
            )))
            .child(
                Button::new("pdf-next", "›")
                    .aria_label("Next page")
                    .enabled(count.is_some_and(|c| current + 1 < c))
                    .tip(Tip::command(crate::commands::pdf_ids::NEXT_PAGE))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| this.viewer_turn(true, cx))),
            )
            .child(
                Button::icon_only("pdf-zoom-out", Icon::Minus, "Zoom out")
                    .enabled(scale > pdf_viewer::MIN_SCALE)
                    .tip(Tip::command(crate::commands::pdf_ids::ZOOM_OUT))
                    .build()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.viewer_zoom(ZoomMode::Scale(step_zoom(scale, false)), cx)
                    })),
            )
            .child(
                hint(format!("{:.0}%", scale * 100.0))
                    .w(px(40.))
                    .text_center(),
            )
            .child(
                Button::icon_only("pdf-zoom-in", Icon::Plus, "Zoom in")
                    .enabled(scale < pdf_viewer::MAX_SCALE)
                    .tip(Tip::command(crate::commands::pdf_ids::ZOOM_IN))
                    .build()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.viewer_zoom(ZoomMode::Scale(step_zoom(scale, true)), cx)
                    })),
            )
            .child(
                list_item("pdf-fit-width", "Width", v.mode == ZoomMode::FitWidth)
                    .tip(Tip::command(crate::commands::pdf_ids::FIT_WIDTH))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.viewer_zoom(ZoomMode::FitWidth, cx)),
                    ),
            )
            .child(
                list_item("pdf-fit-page", "Page", v.mode == ZoomMode::FitPage)
                    .tip(Tip::text("Fit page").describe("Show the whole page"))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.viewer_zoom(ZoomMode::FitPage, cx)),
                    ),
            )
            .child(
                Button::icon_only("pdf-rotate", Icon::RotateCw, "Rotate")
                    .tip(Tip::command(crate::commands::pdf_ids::ROTATE))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| this.viewer_rotate(cx))),
            )
            .child(toolbar_separator())
            // #94 this tab's page history (⌥← / ⌥→), distinct from ⌘[ / ⌘].
            .child(
                Button::icon_only("pdf-page-back", Icon::ArrowLeft, "Previous location in PDF")
                    .enabled(can_back)
                    .tip(match back_to {
                        Some(p) => Tip::command(crate::commands::pdf_ids::PAGE_BACK)
                            .describe(format!("Back to page {}", p + 1)),
                        None => Tip::command(crate::commands::pdf_ids::PAGE_BACK),
                    })
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.run_command(crate::commands::pdf_ids::PAGE_BACK, w, cx)
                    })),
            )
            .child(
                Button::icon_only("pdf-page-forward", Icon::ArrowRight, "Next location in PDF")
                    .enabled(can_forward)
                    .tip(match forward_to {
                        Some(p) => Tip::command(crate::commands::pdf_ids::PAGE_FORWARD)
                            .describe(format!("Forward to page {}", p + 1)),
                        None => Tip::command(crate::commands::pdf_ids::PAGE_FORWARD),
                    })
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.run_command(crate::commands::pdf_ids::PAGE_FORWARD, w, cx)
                    })),
            )
            .child(
                Button::icon_only("pdf-outline-toggle", Icon::PanelLeft, "Outline")
                    .ghost()
                    .toggle(outline_open && !focus)
                    .enabled(!focus)
                    .tip(Tip::command(crate::commands::pdf_ids::TOGGLE_OUTLINE))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.run_command(crate::commands::pdf_ids::TOGGLE_OUTLINE, w, cx)
                    })),
            )
            .child(
                // Labelled while on: the way out stays visible with every other pane hidden.
                Button::new("pdf-focus-mode", if focus { "Exit focus" } else { "" })
                    .icon(if focus {
                        Icon::Minimize
                    } else {
                        Icon::Maximize
                    })
                    .aria_label(if focus {
                        "Exit focus mode"
                    } else {
                        "Focus mode"
                    })
                    .toggle(focus)
                    .tip(Tip::command(crate::commands::pdf_ids::FOCUS_MODE))
                    .build()
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.run_command(crate::commands::pdf_ids::FOCUS_MODE, w, cx)
                    })),
            )
            .when(!focus, |el| {
                el.child(
                    Button::icon_only("pdf-sidebar-toggle", Icon::PanelRight, "Annotations")
                        .ghost()
                        .tip(Tip::command(crate::commands::shell_ids::TOGGLE_INSPECTOR))
                        .build()
                        .on_click(cx.listener(|this, _, w, cx| this.toggle_inspector(w, cx))),
                )
            })
            // #94 Copy moved to the toolbar that floats at a text selection (and ⌘C / the
            // context toolbar's Copy), which leaves room for Save PDF… on one row.
            .child(super::pdf_export_ui::save_pdf_button(
                &self.pdf_export,
                Some(attachment),
                cx,
            ));

        if let Some(failure) = &v.document_failure {
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(toolbar)
                .child(
                    div()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_color(rgb(tok().error_text))
                                .child(failure.to_string()),
                        )
                        .child(hint(
                            "The paper's bibliographic data and other attachments are unaffected.",
                        )),
                )
                .into_any_element();
        }
        // #86: pages with a bitmap this frame (filled only while recording frame timings).
        let timing = crate::frame_timing::enabled();
        let mut painted = Vec::new();
        let pages: Vec<Div> = (0..count.unwrap_or(1))
            .map(|page| {
                let (top, height) = layout
                    .get(page as usize)
                    .copied()
                    .unwrap_or((0.0, 792.0 * scale));
                let size = v
                    .page_points(page)
                    .unwrap_or((612.0, height / scale.max(0.01)));
                let width = size.0 * scale;
                let image = v
                    .cache
                    .peek(&RenderKey::new(v.attachment, page, capped_zoom(zoom, size)))
                    .map(|cached| page_canvas(cached, width, height));
                if timing && image.is_some() {
                    painted.push(page);
                }
                let failure = v.failures.get(&page).map(ToString::to_string);
                let image_only = v.has_text.get(&page) == Some(&false);
                let found: Vec<Div> = match (&find_query, v.geometry.get(&page), v.chars.get(&page))
                {
                    (Some(query), Some((crop, r)), Some(chars)) => {
                        match pdf_viewer::viewport(*crop, rotate(*r, v.turns), scale) {
                            Some(vp) => crate::search::find_in_page(chars, query)
                                .into_iter()
                                .flat_map(|(a, b)| {
                                    chars[a..=b].iter().map(|c| c.quad).collect::<Vec<_>>()
                                })
                                .map(|q| {
                                    let b = vp.quad_to_display(q).bounds();
                                    div()
                                        .absolute()
                                        .left(px(b.left))
                                        .top(px(b.bottom.min(b.top)))
                                        .w(px(b.width().abs()))
                                        .h(px(b.height().abs()))
                                        .bg(rgba(if find_current_page == Some(page) {
                                            tok().find_current_rgba
                                        } else {
                                            tok().find_hit_rgba
                                        }))
                                })
                                .collect(),
                            None => vec![],
                        }
                    }
                    _ => vec![],
                };
                let marks: Vec<Div> =
                    match (
                        v.geometry.get(&page),
                        pdf_viewer::viewport(
                            v.geometry.get(&page).map(|g| g.0).unwrap_or(Rect {
                                left: 0.0,
                                bottom: 0.0,
                                right: 1.0,
                                top: 1.0,
                            }),
                            v.geometry
                                .get(&page)
                                .map(|g| rotate(g.1, v.turns))
                                .unwrap_or(Rotation::R0),
                            scale,
                        ),
                    ) {
                        (Some(_), Some(vp)) => {
                            let on_page: Vec<&cm_protocol::annotations::Annotation> = marks_src
                                .iter()
                                .filter(|a| page_of(a) == Some(page))
                                .collect();
                            // Highlights first, then note markers on top (hit-testing mirrors it).
                            let highlights =
                                on_page.iter().filter(|a| !is_marker(a)).flat_map(|a| {
                                    let color = crate::annotations::rgb(a.color.as_deref());
                                    let chosen = selected_ann == Some(a.id);
                                    quads_of(a)
                                        .iter()
                                        .map(|q| {
                                            let b = vp.quad_to_display(*q).bounds();
                                            div()
                                                .absolute()
                                                .left(px(b.left))
                                                .top(px(b.bottom.min(b.top)))
                                                .w(px(b.width().abs()))
                                                .h(px(b.height().abs()))
                                                .bg(rgba(theme::with_alpha(
                                                    color,
                                                    theme::ANNOTATION_FILL_ALPHA,
                                                )))
                                                .when(chosen, |el| {
                                                    el.border_b_2().border_color(rgb(tok().accent))
                                                })
                                        })
                                        .collect::<Vec<_>>()
                                });
                            let markers = on_page.iter().filter(|a| is_marker(a)).enumerate().map(
                                |(i, a)| {
                                    let chosen = selected_ann == Some(a.id);
                                    let (x, y) = marker_origin(vp, a, i);
                                    div()
                                        .absolute()
                                        .left(px(x))
                                        .top(px(y))
                                        .w(px(MARKER_W))
                                        .h(px(MARKER_H))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(RADIUS.md))
                                        .bg(rgb(tok().warn_bg))
                                        .border_1()
                                        .border_color(rgb(if chosen {
                                            tok().accent
                                        } else {
                                            tok().note_border
                                        }))
                                        .text_size(px(dims().font_caption))
                                        .cursor_pointer()
                                        .child(icon(Icon::StickyNote, tok().warn_text))
                                },
                            );
                            highlights.chain(markers).collect()
                        }
                        _ => vec![],
                    };
                let overlays: Vec<Div> =
                    match (selection, v.geometry.get(&page), v.chars.get(&page)) {
                        (Some((a, b)), Some((crop, r)), Some(chars)) => {
                            match (
                                page_range(page, chars.len(), a, b),
                                pdf_viewer::viewport(*crop, rotate(*r, v.turns), scale),
                            ) {
                                (Some(range), Some(vp)) => chars[range]
                                    .iter()
                                    .map(|c| {
                                        let b = vp.quad_to_display(c.quad).bounds();
                                        // Display quads are top-left origin: "bottom" is the smaller y.
                                        div()
                                            .absolute()
                                            .left(px(b.left))
                                            .top(px(b.bottom.min(b.top)))
                                            .w(px(b.width().abs()))
                                            .h(px(b.height().abs()))
                                            .bg(rgba(tok().pdf_selection_rgba))
                                    })
                                    .collect(),
                                _ => vec![],
                            }
                        }
                        _ => vec![],
                    };
                div()
                    .absolute()
                    .top(px(top))
                    .left(px(((pane_w - width) / 2.0).max(0.0)))
                    .w(px(width))
                    .h(px(height))
                    .bg(rgb(tok().surface))
                    .border_1()
                    .border_color(rgb(tok().border))
                    .shadow(shadow_of(theme::Elevation::Raised))
                    .child(match image {
                        Some(canvas) => canvas,
                        None => div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(hint(
                                failure.unwrap_or_else(|| format!("Rendering page {}…", page + 1)),
                            ))
                            .into_any_element(),
                    })
                    .children(marks)
                    .children(found)
                    .children(overlays)
                    .when(image_only, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top_1()
                                .right_1()
                                .px_2()
                                .rounded(px(RADIUS.md))
                                .bg(rgba(tok().badge_rgba))
                                .text_color(rgb(tok().on_accent))
                                .text_size(px(dims().font_caption))
                                .child("Image-only page: no selectable text"),
                        )
                    })
            })
            .collect();
        if timing {
            let top = -f32::from(v.scroll.offset().y);
            crate::frame_timing::motion(crate::frame_timing::Span::PdfScroll, top);
            crate::frame_timing::pdf_painted(visible_pages(&layout, top, v.pane().1), &painted);
        }
        let total_height = layout
            .last()
            .map_or(0.0, |(t, h)| t + h + pdf_viewer::PAGE_GAP);
        let total_width = (0..count.unwrap_or(1))
            .filter_map(|p| v.page_points(p))
            .map(|(w, _)| w * scale)
            .fold(0.0f32, f32::max);
        let canvas_width = total_width.max(pane_w);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(toolbar)
            .children(annotation_bars)
            .children(find_bar)
            .child(
                div().flex_1().min_h_0().flex().children(outline).child(
                    div()
                        .id("pdf-pages")
                        .on_action(cx.listener(|this, _: &AnnotationUndo, _, cx| this.ann_undo(cx)))
                        .on_action(cx.listener(|this, _: &AnnotationRedo, _, cx| this.ann_redo(cx)))
                        .key_context("PdfViewer")
                        .on_key_down(cx.listener(Self::viewer_key))
                        .track_focus(&self.viewer_focus)
                        .on_action(cx.listener(|this, _: &CopySelection, w, cx| {
                            this.run_command(crate::commands::pdf_ids::COPY_SELECTION, w, cx)
                        }))
                        .flex_1()
                        .min_h_0()
                        .overflow_scroll()
                        .track_scroll(&v.scroll)
                        .bg(rgb(tok().pdf_canvas))
                        .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                this.viewer_focus.focus(window, cx);
                                // Text selection always starts here; whether this was a click on
                                // a highlight/note is decided on mouse-up.
                                if let Some(v) = &mut this.viewer {
                                    let caret = v.caret_at(event.position);
                                    v.anchor = caret;
                                    v.head = caret;
                                    v.dragging = caret.is_some();
                                    v.press = Some(event.position);
                                    v.dragged = false;
                                }
                                cx.notify();
                            }),
                        )
                        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                            let Some(v) = &mut this.viewer else { return };
                            if let Some(press) = v.press
                                && event.dragging()
                            {
                                let (dx, dy) = (
                                    f32::from(event.position.x - press.x),
                                    f32::from(event.position.y - press.y),
                                );
                                if dx.abs() > CLICK_SLOP || dy.abs() > CLICK_SLOP {
                                    v.dragged = true;
                                }
                            }
                            if v.dragging
                                && event.dragging()
                                && let Some(caret) = v.caret_at(event.position)
                                && v.head != Some(caret)
                            {
                                v.head = Some(caret);
                                cx.notify();
                            }
                        }))
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseUpEvent, _, _| {
                                if let Some(v) = &mut this.viewer {
                                    v.dragging = false;
                                    v.press = None;
                                }
                            }),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, event: &MouseUpEvent, _, cx| {
                                let mut clicked = None;
                                if let Some(v) = &mut this.viewer {
                                    v.dragging = false;
                                    let press = v.press.take();
                                    let click = !v.dragged && v.anchor == v.head;
                                    if click {
                                        // A click without a drag clears the text selection...
                                        v.anchor = None;
                                        v.head = None;
                                        // ...and selects the topmost highlight/note under it.
                                        if !event.modifiers.shift {
                                            clicked = press.and_then(|p| {
                                                v.annotation_at(
                                                    this.ann.for_attachment(v.attachment),
                                                    p,
                                                )
                                            });
                                        }
                                    }
                                }
                                if clicked.is_some() {
                                    this.ann_select(clicked, cx);
                                }
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .relative()
                                .w(px(canvas_width))
                                .h(px(total_height))
                                .children(pages)
                                .when_some(float_at.zip(floating), |el, ((x, y), bar)| {
                                    el.child(
                                        bar.absolute()
                                            .left(px(x
                                                .min(canvas_width - FLOAT_TOOLBAR_WIDTH)
                                                .max(4.)))
                                            .top(px(y)),
                                    )
                                }),
                        ),
                ),
            )
            .into_any_element()
    }
    /// #94 the floating annotation toolbar at a text selection: the M6-17 actions for
    /// selected text (Highlight, Add note, Copy) and Cite, from the Command Registry with
    /// their availability, captured target and shortcut (same as the context toolbar).
    fn floating_toolbar(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::commands::{self, Group, contextual_actions};
        let action = self.action_context();
        let hints = self.key_hints();
        let context = self.command_context(&action);
        let mut items: Vec<commands::ActionItem> = contextual_actions(Group::PdfText)
            .iter()
            .map(|a| commands::item(&self.registry, &hints, &context, a.command, Some(a.label)))
            .collect();
        items.push(commands::item(
            &self.registry,
            &hints,
            &context,
            crate::commands::ids::COPY,
            Some("Cite"),
        ));
        div()
            .id("pdf-float-toolbar")
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .rounded(px(RADIUS.md))
            .bg(rgb(tok().surface))
            .border_1()
            .border_color(rgb(tok().border))
            .shadow(shadow_of(theme::Elevation::Floating))
            .role(Role::Toolbar)
            .aria_label("Selection actions")
            // A press here is not the start of a new text selection.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(items.into_iter().enumerate().map(|(i, item)| {
                let reason = match item.availability {
                    commands::Availability::Disabled(reason) => Some(reason),
                    commands::Availability::Enabled => None,
                };
                let tip = match reason {
                    Some(reason) => Tip::command(item.id).describe(reason.text()),
                    None => Tip::command(item.id),
                };
                let mut button = Button::new(("pdf-float", i), item.label)
                    .enabled(item.enabled())
                    .reason(reason.is_some())
                    .tip(tip);
                if let Some(icon) = item.icon {
                    button = button.icon(icon);
                }
                let id = item.id;
                let invocation = item.invocation;
                button.build().flex_none().on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        match (invocation.clone(), reason) {
                            (Some(invocation), _) => this.run_invocation(invocation, window, cx),
                            (None, Some(reason)) => this.refuse(id, reason, cx),
                            (None, None) => {}
                        }
                        cx.notify();
                    },
                ))
            }))
    }
    fn highlight_selection(&mut self, cx: &mut Context<Self>) {
        // PR #121 review: the highlight would join the loaded paper's list, not this PDF's.
        if !self.pdf_tab_writable() {
            return self.status("The PDF's paper is still loading; try again", false, cx);
        }
        let color = self.ann.color;
        let Some(v) = &mut self.viewer else { return };
        let annotations = v.selection_annotations(color);
        if annotations.is_empty() {
            self.status("Select text first (drag across it)", true, cx);
            return;
        }
        v.anchor = None;
        v.head = None;
        for annotation in annotations {
            self.ann_create(annotation);
        }
        cx.notify();
    }
    /// Highlight/note/undo row plus the note editor and the selected-annotation editor.
    fn annotation_bars(
        &self,
        has_selection: bool,
        current: u32,
        attachment: AttachmentId,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        // PR #121 review: annotation writes wait for the PDF tab's paper to load.
        let writable = self.pdf_tab_writable();
        let mut bars = vec![
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(rgb(tok().border))
                .child(self.color_swatches(
                    "pdf-hl-color",
                    Some(self.ann.color),
                    cx,
                    |this, c, cx| {
                        this.ann.color = c;
                        cx.notify();
                    },
                ))
                .child(
                    primary_button("pdf-highlight", "Highlight", has_selection && writable)
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.run_command(crate::commands::pdf_ids::HIGHLIGHT, w, cx)
                        })),
                )
                .child(
                    icon_button("pdf-note", Icon::Plus, "Note", writable).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.ann.note_open = !this.ann.note_open;
                            if this.ann.note_open {
                                this.ann.note.focus_handle(cx).focus(window, cx);
                            }
                            cx.notify();
                        },
                    )),
                )
                .child(div().flex_1())
                .child(
                    Button::icon_only("pdf-undo", Icon::Undo, "Undo annotation change")
                        .enabled(self.ann_can_undo() && self.pdf_tab_writable())
                        .tip(Tip::text("Undo annotation change").action(Bound::AnnotationUndo))
                        .build()
                        .on_click(cx.listener(|this, _, _, cx| this.ann_undo(cx))),
                )
                .child(
                    Button::icon_only("pdf-redo", Icon::Redo, "Redo annotation change")
                        .enabled(self.ann_can_redo() && self.pdf_tab_writable())
                        .tip(Tip::text("Redo annotation change").action(Bound::AnnotationRedo))
                        .build()
                        .on_click(cx.listener(|this, _, _, cx| this.ann_redo(cx))),
                ),
        ];
        if self.ann.note_open {
            bars.push(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(tok().border))
                    .child(hint(format!("Note on p. {}", current + 1)))
                    .child(div().flex_1().child(self.ann.note.clone()))
                    .child(primary_button("pdf-note-save", "Add", true).on_click(
                        cx.listener(move |this, _, _, cx| this.ann_save_note(current, cx)),
                    )),
            );
        }
        if let Some(a) = self
            .ann
            .selected()
            .filter(|a| a.attachment_id == attachment)
        {
            let id = a.id;
            bars.push(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(tok().border))
                    .bg(rgb(tok().note_bg))
                    .child(hint(match page_of(a) {
                        Some(p) => format!("Selected · p. {}", p + 1),
                        None => "Selected · unresolved".into(),
                    }))
                    .when(placement(a).is_some_and(|p| p.manual), |el| {
                        el.child(
                            primary_button(
                                "pdf-ann-place",
                                format!("Place on p. {}", current + 1),
                                true,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| this.ann_place_on_page(id, current, cx),
                            )),
                        )
                    })
                    .when(a.kind == AnnotationKind::Highlight, |el| {
                        el.child(self.color_swatches(
                            "pdf-ann-color",
                            a.color.as_deref(),
                            cx,
                            |this, c, _| {
                                // Re-picking the current colour is not an edit.
                                if let Some(id) = this
                                    .ann
                                    .selected()
                                    .filter(|a| a.color.as_deref() != Some(c))
                                    .map(|a| a.id)
                                {
                                    this.ann_update(
                                        id,
                                        AnnotationPatch {
                                            color: Some(Some(c.to_owned())),
                                            comment: None,
                                        },
                                    );
                                }
                            },
                        ))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(120.))
                            .child(self.ann.comment.clone()),
                    )
                    .child(
                        button("pdf-ann-save", "Save", true)
                            .on_click(cx.listener(|this, _, _, cx| this.ann_save_comment(cx))),
                    )
                    .child(
                        Button::new("pdf-ann-delete", "Delete")
                            .danger()
                            .build()
                            .on_click(cx.listener(move |this, _, _, _| this.ann_delete(id))),
                    )
                    .child(
                        Button::icon_only("pdf-ann-close", Icon::X, "Close annotation")
                            .ghost()
                            .build()
                            .on_click(cx.listener(|this, _, _, cx| this.ann_select(None, cx))),
                    ),
            );
        }
        bars
    }
    fn find_bar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(rgb(tok().border))
            .child(div().w(px(200.)).child(self.find.input.clone()))
            .child(
                Button::icon_only("find-prev", Icon::ArrowUp, "Previous match")
                    .enabled(!self.find.pages.is_empty())
                    .tip(Tip::command(crate::commands::pdf_ids::FIND_PREVIOUS))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| this.find_step(false, cx))),
            )
            .child(
                Button::icon_only("find-next", Icon::ArrowDown, "Next match")
                    .enabled(!self.find.pages.is_empty())
                    .tip(Tip::command(crate::commands::pdf_ids::FIND_NEXT))
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| this.find_step(true, cx))),
            )
            .child(hint(self.find.status.clone()).flex_1())
            .child(
                Button::icon_only("find-close", Icon::X, "Close find")
                    .ghost()
                    .build()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.find.open = false;
                        this.reset_find();
                        cx.notify();
                    })),
            )
    }
    /// #94 make sure a PDF tab is shown for a PDF command: the active one, else the open
    /// paper's chosen (or first) PDF in its tab. `false` (with the reason in the status bar)
    /// when there is no PDF to show.
    pub(super) fn show_pdf_tab(&mut self, cx: &mut Context<Self>) -> bool {
        if self.active_pdf().is_some() {
            return true;
        }
        let paper = self.editor.as_ref().map(|p| p.id);
        // Only the open paper's own attachments (never a list left from another paper).
        let attachment = if paper.is_some() && self.host.paper == paper {
            self.host
                .selected
                .or_else(|| self.host.attachments.first().map(|(a, _)| a.id))
        } else {
            None
        };
        match (paper, attachment) {
            (Some(paper), Some(attachment)) => {
                self.open_pdf(
                    crate::shell::PdfRef { paper, attachment },
                    None,
                    crate::shell::OpenMode::Reuse,
                    cx,
                );
                self.active_pdf().is_some()
            }
            (Some(_), None) if self.host.paper != paper || self.busy(Lane::Attachments) => {
                self.status(
                    "The paper's attachments are still loading; try again",
                    false,
                    cx,
                );
                false
            }
            (Some(_), None) => {
                self.status("No PDF is attached to this paper", true, cx);
                false
            }
            (None, _) => {
                self.status("Open a PDF attachment first", true, cx);
                false
            }
        }
    }
    pub(super) fn highlight_selection_command(&mut self, cx: &mut Context<Self>) {
        self.highlight_selection(cx);
    }
    /// Palette/keymap entry points for viewer controls (same code paths as the toolbar).
    pub(super) fn viewer_command(&mut self, id: &str, cx: &mut Context<Self>) {
        use crate::commands::pdf_ids as pdf;
        let scale = self.viewer.as_ref().map_or(1.0, |v| v.scale);
        match id {
            pdf::ZOOM_IN => self.viewer_zoom(ZoomMode::Scale(step_zoom(scale, true)), cx),
            pdf::ZOOM_OUT => self.viewer_zoom(ZoomMode::Scale(step_zoom(scale, false)), cx),
            pdf::FIT_WIDTH => self.viewer_zoom(ZoomMode::FitWidth, cx),
            pdf::ROTATE => self.viewer_rotate(cx),
            _ => {}
        }
    }
}
