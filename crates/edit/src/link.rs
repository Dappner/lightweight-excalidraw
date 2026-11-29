//! Element links (`link`): the link icon at an element's top-right corner, the link under the
//! pointer, setting and removing a link, and what a link points at.
//!
//! Ported from `components/hyperlink/helpers.ts` (`getLinkHandleFromCoords`,
//! `isPointHittingLinkIcon`, `isPointHittingLink`), `renderer/staticScene.ts` (`renderLinkIcon`),
//! `App.tsx` (`getElementLinkAtPosition`, `scrollToContent` for element links),
//! `components/hyperlink/Hyperlink.tsx` (`handleSubmit`, `handleRemove`, `getContextMenuLabel`) and
//! `actions/actionLink.tsx` (its `predicate`). Normalising and sanitising live in
//! [`excalidraw_render::link`].

use excalidraw_render::link::{element_link_id, normalize_link, openable_url};

use crate::{Document, Element, Point, Rect, math::rotate};

/// `DEFAULT_LINK_SIZE`: the icon's side, in screen points.
pub const DEFAULT_LINK_SIZE: f64 = 14.0;

/// Where an element's link icon is drawn: an axis-aligned box in scene units (its size is
/// [`DEFAULT_LINK_SIZE`] screen points), drawn rotated by `angle` about its centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinkIcon {
    pub rect: Rect,
    pub angle: f64,
    /// The link goes to an element of this drawing (Excalidraw draws an arrow instead of the
    /// external-link icon).
    pub element_link: bool,
}

/// What following a link does.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkTarget {
    /// Open this URL in the browser or mail program (only `http`, `https` and `mailto`).
    Url(String),
    /// Scroll to these elements of this drawing (`?element=<id>` naming an element or group here).
    Elements(Vec<String>),
    /// Nothing to follow (another scheme, a relative path, an Obsidian `[[note]]` link, ...).
    None,
}

impl Document {
    /// `getLinkHandleFromCoords`: the link icon of element `id` at `zoom`, if it has a link. Like
    /// the `ne` resize handle, just outside the top-right corner, turning with the element.
    pub fn link_icon(&self, id: &str, zoom: f64) -> Option<LinkIcon> {
        let el = self.element(id).filter(|e| !e.is_deleted)?;
        let link = el.link.as_deref().filter(|l| !l.is_empty())?;
        let [_, y1, x2, _, cx, cy] = self.abs_coords(el);
        let size = DEFAULT_LINK_SIZE / zoom;
        let centering_offset = (DEFAULT_LINK_SIZE - 8.0) / (2.0 * zoom);
        let dashed_line_margin = 4.0 / zoom;
        let x = x2 + dashed_line_margin - centering_offset;
        let y = y1 - dashed_line_margin - size + centering_offset;
        let c = rotate(Point::new(x + size / 2.0, y + size / 2.0), Point::new(cx, cy), el.angle);
        Some(LinkIcon {
            rect: Rect { x: c.x - size / 2.0, y: c.y - size / 2.0, width: size, height: size },
            angle: el.angle,
            element_link: matches!(self.link_target(link), LinkTarget::Elements(_)),
        })
    }

    /// The elements whose link icon is drawn: live elements with a link that are not selected
    /// (`renderLinkIcon`), with their icons.
    pub fn link_icons(&self, zoom: f64) -> Vec<(String, LinkIcon)> {
        self.elements()
            .iter()
            .filter(|e| !e.is_deleted && e.link.as_deref().is_some_and(|l| !l.is_empty()))
            .filter(|e| !self.selection.contains(&e.id))
            .filter_map(|e| Some((e.id.clone(), self.link_icon(&e.id, zoom)?)))
            .collect()
    }

    /// `isPointHittingLink` (outside view mode): `p` is on the link icon of `el`, which has a link
    /// and is not selected.
    fn hits_link(&self, el: &Element, p: Point, zoom: f64) -> bool {
        if self.selection.contains(&el.id) {
            return false;
        }
        let Some(icon) = self.link_icon(&el.id, zoom) else { return false };
        let t = 4.0 / zoom;
        let r = icon.rect;
        p.x > r.x - t && p.x < r.x + t + r.width && p.y > r.y - t && p.y < r.y + r.height + t
    }

    /// `getElementLinkAtPosition`: the element whose link icon is at `p`, among the element under
    /// the pointer and those above it, topmost first.
    pub fn link_at(&self, p: Point, zoom: f64) -> Option<String> {
        let hit = self.element_at(p, zoom, false);
        let elements: Vec<&Element> = self.elements().iter().filter(|e| !e.is_deleted).collect();
        let mut hit_index: Option<usize> = None;
        for (index, el) in elements.iter().enumerate().rev() {
            if hit.as_deref() == Some(el.id.as_str()) {
                hit_index = Some(index);
            }
            let at_or_above_hit = hit_index.is_none_or(|h| index >= h);
            if at_or_above_hit && el.link.as_deref().is_some_and(|l| !l.is_empty()) && self.hits_link(el, p, zoom) {
                return Some(el.id.clone());
            }
        }
        None
    }

    /// The element a link can be added to or edited on: the one selected element
    /// (`actionLink`'s `predicate`).
    pub fn link_subject(&self) -> Option<String> {
        match self.selection.as_slice() {
            [id] => self.element(id).filter(|e| !e.is_deleted).map(|e| e.id.clone()),
            _ => None,
        }
    }

    /// Set the link of element `id` to `text` normalised (`normalizeLink(value) || null`, as the
    /// link editor's `handleSubmit` does); empty text removes it (`link: null`). One undo entry;
    /// `false` if nothing changed.
    pub fn set_link(&mut self, id: &str, text: &str) -> bool {
        let link = normalize_link(text);
        let link = (!link.is_empty()).then_some(link);
        let changed = self.update(id, |e| e.link = link);
        changed && self.commit()
    }

    /// What following `link` does. A link with `?element=<id>` naming an element or group of this
    /// drawing scrolls to it (Excalidraw also requires the link to be on its own host, which a
    /// desktop app doesn't have); otherwise only web and mail links are opened
    /// ([`excalidraw_render::link::openable_url`]).
    pub fn link_target(&self, link: &str) -> LinkTarget {
        if let Some(id) = element_link_id(&normalize_link(link)) {
            let ids = self.elements_for_link_id(&id);
            if !ids.is_empty() {
                return LinkTarget::Elements(ids);
            }
        }
        match openable_url(link) {
            Some(url) => LinkTarget::Url(url),
            None => LinkTarget::None,
        }
    }

    /// Where the link popover of element `id` hangs from (`getCoordsForPopover`): the middle of
    /// the element's top edge, in scene units.
    pub fn link_popover_anchor(&self, id: &str) -> Option<Point> {
        let el = self.element(id).filter(|e| !e.is_deleted)?;
        let [x1, y1, ..] = self.abs_coords(el);
        Some(Point::new(x1 + el.width / 2.0, y1))
    }

    /// The scene-space half of `shouldHideLinkPopup`: whether `p` is over element `id`'s bounding
    /// box (`hitElementBoundingBox`) or in the band above it that leads up to the popover, which
    /// is `space_above` scene units high (`SPACE_BOTTOM`, which Excalidraw applies in scene
    /// units here). The popover itself is tested by the caller, on screen.
    pub fn link_popover_keeps_open(&self, id: &str, p: Point, space_above: f64) -> bool {
        let Some(el) = self.element(id).filter(|e| !e.is_deleted) else { return false };
        let [bx1, by1, bx2, by2] = self.element_bounds(el);
        if p.x >= bx1 && p.x <= bx2 && p.y >= by1 && p.y <= by2 {
            return true;
        }
        let [x1, y1, x2, ..] = self.abs_coords(el);
        p.x >= x1 && p.x <= x2 && p.y >= y1 - space_above && p.y <= y1
    }

    /// `getElementsFromId`: the live element with id `id`, or the members of group `id`.
    fn elements_for_link_id(&self, id: &str) -> Vec<String> {
        self.elements()
            .iter()
            .filter(|e| !e.is_deleted && (e.id == id || e.group_ids.iter().any(|g| g == id)))
            .map(|e| e.id.clone())
            .collect()
    }
}
