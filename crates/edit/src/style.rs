//! Element properties: the style panel and the defaults new elements are created with.
//!
//! Ported from Excalidraw 0.18.1 `actions/actionProperties.tsx` (`changeProperty`,
//! `actionChangeStrokeColor` and the other property actions), `scene/comparisons.ts` (which
//! controls are shown), `zindex.ts` and `fractionalIndex.ts`. The five stroke widths and the XS
//! font size are the values Obsidian's Excalidraw (`@zsviczian/excalidraw`) shows in the panel
//! the screenshots were taken from; 0.18.1 itself has three widths and four sizes.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use excalidraw_render::model::Roundness;
use excalidraw_render::text::{self, metrics};

use crate::{Document, Element, findex::generate_key_between, linear::set_points};

/// Shape stroke widths, thin to thick. The middle one (2) is Excalidraw's default.
pub const STROKE_WIDTHS: [f64; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];
/// Freedraw stores half of that, the way the Obsidian fork's `FREEDRAW_STROKE_WIDTH` does.
pub const FREEDRAW_STROKE_WIDTHS: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];
/// XS, S, M, L, XL. M (20) is `DEFAULT_FONT_SIZE`.
pub const FONT_SIZES: [f64; 5] = [12.0, 16.0, 20.0, 28.0, 36.0];

/// `currentItemArrowType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ArrowType {
    Sharp,
    #[default]
    Round,
    Elbow,
}

/// What a shape or text tool is about to create. The panel edits this when nothing is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleSubject {
    Rectangle,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Freedraw,
    Text,
}

/// Defaults for new elements, Excalidraw's `currentItem*`. Remembered by the app, not the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemStyle {
    pub stroke_color: String,
    pub background_color: String,
    pub fill_style: String,
    pub stroke_width: f64,
    pub stroke_style: String,
    pub roughness: f64,
    /// `currentItemRoundness == "round"`.
    pub edges_round: bool,
    pub font_family: i64,
    pub font_size: f64,
    pub text_align: String,
    pub opacity: f64,
    pub start_arrowhead: Option<String>,
    pub end_arrowhead: Option<String>,
    pub arrow_type: ArrowType,
}

impl Default for ItemStyle {
    fn default() -> Self {
        Self {
            stroke_color: "#1e1e1e".into(),
            background_color: "transparent".into(),
            fill_style: "solid".into(),
            stroke_width: 2.0,
            stroke_style: "solid".into(),
            roughness: 1.0,
            edges_round: true,
            font_family: text::EXCALIFONT,
            font_size: 20.0,
            text_align: "left".into(),
            opacity: 100.0,
            start_arrowhead: None,
            end_arrowhead: Some("arrow".into()),
            arrow_type: ArrowType::Round,
        }
    }
}

/// One property as the panel shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Prop<T> {
    /// The section is not drawn.
    Hidden,
    /// Shown, and nothing is highlighted (the selection disagrees).
    Mixed,
    Value(T),
}

impl<T> Prop<T> {
    pub fn value(&self) -> Option<&T> {
        match self {
            Prop::Value(v) => Some(v),
            _ => None,
        }
    }
}

/// A property change. One call is one undo entry, except [`StyleChange::Opacity`], which the
/// slider previews and then commits with [`Document::commit`].
#[derive(Clone, Debug, PartialEq)]
pub enum StyleChange {
    StrokeColor(String),
    BackgroundColor(String),
    FillStyle(String),
    /// Index into [`STROKE_WIDTHS`] (freedraw elements get the matching freedraw width).
    StrokeWidth(usize),
    StrokeStyle(String),
    Roughness(f64),
    EdgesRound(bool),
    ArrowType(ArrowType),
    StartArrowhead(Option<String>),
    EndArrowhead(Option<String>),
    FontFamily(i64),
    FontSize(f64),
    TextAlign(String),
    VerticalAlign(String),
    /// Not committed. Call [`Document::commit`] when the drag ends.
    Opacity(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZOrder {
    SendToBack,
    SendBackward,
    BringForward,
    BringToFront,
}

/// Everything the properties panel needs for one selection (or one tool's defaults).
#[derive(Clone, Debug, PartialEq)]
pub struct PanelModel {
    pub stroke_color: Prop<String>,
    pub background_color: Prop<String>,
    pub fill_style: Prop<String>,
    pub stroke_width: Prop<usize>,
    pub stroke_style: Prop<String>,
    pub roughness: Prop<f64>,
    pub edges_round: Prop<bool>,
    pub arrow_type: Prop<ArrowType>,
    pub start_arrowhead: Prop<Option<String>>,
    pub end_arrowhead: Prop<Option<String>>,
    pub font_family: Prop<i64>,
    pub font_size: Prop<f64>,
    pub text_align: Prop<String>,
    pub vertical_align: Prop<String>,
    pub opacity: Prop<f64>,
    pub layers: bool,
}

impl ItemStyle {
    /// Fold a panel edit into the defaults for the next element.
    pub fn apply(&mut self, change: &StyleChange) {
        match change {
            StyleChange::StrokeColor(v) => self.stroke_color = v.clone(),
            StyleChange::BackgroundColor(v) => self.background_color = v.clone(),
            StyleChange::FillStyle(v) => self.fill_style = v.clone(),
            StyleChange::StrokeWidth(slot) => self.stroke_width = STROKE_WIDTHS[(*slot).min(STROKE_WIDTHS.len() - 1)],
            StyleChange::StrokeStyle(v) => self.stroke_style = v.clone(),
            StyleChange::Roughness(v) => self.roughness = *v,
            StyleChange::EdgesRound(v) => self.edges_round = *v,
            StyleChange::ArrowType(v) => self.arrow_type = *v,
            StyleChange::StartArrowhead(v) => self.start_arrowhead = v.clone(),
            StyleChange::EndArrowhead(v) => self.end_arrowhead = v.clone(),
            StyleChange::FontFamily(v) => self.font_family = *v,
            StyleChange::FontSize(v) => self.font_size = *v,
            StyleChange::TextAlign(v) => self.text_align = v.clone(),
            StyleChange::VerticalAlign(_) => {}
            StyleChange::Opacity(v) => self.opacity = *v,
        }
    }

    /// The panel while a tool is active and nothing is selected: every value is this style.
    pub fn panel(&self, subject: StyleSubject) -> PanelModel {
        let shape = matches!(
            subject,
            StyleSubject::Rectangle
                | StyleSubject::Diamond
                | StyleSubject::Ellipse
                | StyleSubject::Arrow
                | StyleSubject::Line
                | StyleSubject::Freedraw
        );
        let arrow = subject == StyleSubject::Arrow;
        let text = subject == StyleSubject::Text;
        let freedraw = subject == StyleSubject::Freedraw;
        let background = matches!(
            subject,
            StyleSubject::Rectangle
                | StyleSubject::Diamond
                | StyleSubject::Ellipse
                | StyleSubject::Line
                | StyleSubject::Freedraw
        );
        let round = matches!(subject, StyleSubject::Rectangle | StyleSubject::Diamond | StyleSubject::Line);
        PanelModel {
            stroke_color: Prop::Value(self.stroke_color.clone()),
            background_color: if background { Prop::Value(self.background_color.clone()) } else { Prop::Hidden },
            fill_style: if background && !is_transparent(&self.background_color) {
                Prop::Value(self.fill_style.clone())
            } else {
                Prop::Hidden
            },
            stroke_width: if shape { Prop::Value(width_slot(self.stroke_width)) } else { Prop::Hidden },
            stroke_style: if shape && !freedraw { Prop::Value(self.stroke_style.clone()) } else { Prop::Hidden },
            roughness: if shape && !freedraw { Prop::Value(self.roughness) } else { Prop::Hidden },
            edges_round: if round { Prop::Value(self.edges_round) } else { Prop::Hidden },
            arrow_type: if arrow { Prop::Value(self.arrow_type) } else { Prop::Hidden },
            start_arrowhead: if arrow { Prop::Value(self.start_arrowhead.clone()) } else { Prop::Hidden },
            end_arrowhead: if arrow { Prop::Value(self.end_arrowhead.clone()) } else { Prop::Hidden },
            font_family: if text { Prop::Value(self.font_family) } else { Prop::Hidden },
            font_size: if text { Prop::Value(self.font_size) } else { Prop::Hidden },
            text_align: if text { Prop::Value(self.text_align.clone()) } else { Prop::Hidden },
            vertical_align: Prop::Hidden,
            opacity: Prop::Value(self.opacity),
            layers: false,
        }
    }
}

fn is_transparent(color: &str) -> bool {
    let c = color.trim().to_ascii_lowercase();
    c.is_empty() || c == "transparent" || c == "#0000" || c == "#00000000"
}

fn width_slot(width: f64) -> usize {
    STROKE_WIDTHS.iter().position(|w| (*w - width).abs() < 0.01).unwrap_or(2)
}

fn has_stroke_color(kind: &str) -> bool {
    !matches!(kind, "image" | "frame" | "magicframe")
}

fn has_background(kind: &str) -> bool {
    matches!(kind, "rectangle" | "iframe" | "embeddable" | "ellipse" | "diamond" | "line" | "freedraw")
}

fn has_stroke_width(kind: &str) -> bool {
    matches!(kind, "rectangle" | "iframe" | "embeddable" | "ellipse" | "diamond" | "freedraw" | "arrow" | "line")
}

fn has_stroke_style(kind: &str) -> bool {
    matches!(kind, "rectangle" | "iframe" | "embeddable" | "ellipse" | "diamond" | "arrow" | "line")
}

fn can_change_roundness(kind: &str) -> bool {
    matches!(kind, "rectangle" | "iframe" | "embeddable" | "line" | "diamond" | "image")
}

fn is_text(kind: &str) -> bool {
    kind == "text"
}

fn arrow_type_of(el: &Element) -> ArrowType {
    if el.elbowed {
        ArrowType::Elbow
    } else if el.roundness.is_some() {
        ArrowType::Round
    } else {
        ArrowType::Sharp
    }
}

fn roundness_for(kind: &str, round: bool) -> Option<Roundness> {
    if !round {
        return None;
    }
    let kind = if matches!(kind, "rectangle" | "iframe" | "embeddable" | "image") { 3 } else { 2 };
    Some(Roundness { kind, value: None })
}

/// Write `style` into a new element's JSON. Arrowheads are only applied to arrows; lines stay
/// bare, matching `App.tsx`.
pub(crate) fn stamp_new_element(raw: &mut Map<String, Value>, style: &ItemStyle, kind: &str) {
    raw.insert("strokeColor".into(), json!(style.stroke_color));
    raw.insert("backgroundColor".into(), json!(style.background_color));
    raw.insert("fillStyle".into(), json!(style.fill_style));
    let width =
        if kind == "freedraw" { FREEDRAW_STROKE_WIDTHS[width_slot(style.stroke_width)] } else { style.stroke_width };
    raw.insert("strokeWidth".into(), crate::document::number(width));
    raw.insert("strokeStyle".into(), json!(style.stroke_style));
    raw.insert("roughness".into(), crate::document::number(style.roughness));
    raw.insert("opacity".into(), crate::document::number(style.opacity));
    if kind == "arrow" {
        raw.insert(
            "roundness".into(),
            if style.arrow_type == ArrowType::Round { json!({ "type": 2 }) } else { Value::Null },
        );
        raw.insert("elbowed".into(), json!(style.arrow_type == ArrowType::Elbow));
        raw.insert("startArrowhead".into(), style.start_arrowhead.clone().map_or(Value::Null, Value::String));
        raw.insert("endArrowhead".into(), style.end_arrowhead.clone().map_or(Value::Null, Value::String));
    } else if can_change_roundness(kind) || kind == "ellipse" {
        raw.insert(
            "roundness".into(),
            roundness_for(kind, style.edges_round).map_or(Value::Null, |r| json!({ "type": r.kind })),
        );
    }
}

impl Document {
    pub fn creation_style(&self) -> &ItemStyle {
        &self.creation
    }

    pub fn set_creation_style(&mut self, style: ItemStyle) {
        self.creation = style;
    }

    pub fn view_background(&self) -> String {
        self.scene.app_state.view_background_color.clone().unwrap_or_else(|| "#ffffff".into())
    }

    /// `appState.viewBackgroundColor`. One undo entry.
    pub fn set_view_background(&mut self, color: &str) -> bool {
        if self.view_background() == color {
            return false;
        }
        self.note_background();
        self.write_background(color);
        self.commit()
    }

    /// The panel for `ids` (selected elements, or the text element open in the editor).
    pub fn style_of(&self, ids: &[String]) -> PanelModel {
        let elements = self.targets(ids, true);
        let shapes: Vec<&Element> = elements.iter().copied().filter(|e| e.container_id.is_none()).collect();
        let texts: Vec<&Element> = elements.iter().copied().filter(|e| is_text(&e.kind)).collect();
        let stroke: Vec<&Element> = elements.iter().copied().filter(|e| has_stroke_color(&e.kind)).collect();
        let background: Vec<&Element> = shapes.iter().copied().filter(|e| has_background(&e.kind)).collect();
        let widths: Vec<&Element> = shapes.iter().copied().filter(|e| has_stroke_width(&e.kind)).collect();
        let styled: Vec<&Element> = shapes.iter().copied().filter(|e| has_stroke_style(&e.kind)).collect();
        let round: Vec<&Element> = shapes.iter().copied().filter(|e| can_change_roundness(&e.kind)).collect();
        let arrows: Vec<&Element> = shapes.iter().copied().filter(|e| e.kind == "arrow").collect();
        let alignable: Vec<&Element> = texts
            .iter()
            .copied()
            .filter(|t| match t.container_id.as_deref().and_then(|id| self.element(id)) {
                Some(c) => c.kind != "arrow",
                None => true,
            })
            .collect();
        let valign: Vec<&Element> = texts
            .iter()
            .copied()
            .filter(|t| t.container_id.as_deref().and_then(|id| self.element(id)).is_some_and(|c| c.kind != "arrow"))
            .collect();
        let show_fill = background.iter().any(|e| !is_transparent(&e.background_color));
        PanelModel {
            stroke_color: prop_of(&stroke, |e| e.stroke_color.clone()),
            background_color: prop_of(&background, |e| e.background_color.clone()),
            fill_style: if show_fill { prop_of(&background, |e| e.fill_style.clone()) } else { Prop::Hidden },
            stroke_width: match prop_of(&widths, stroke_slot) {
                Prop::Value(slot) if slot >= STROKE_WIDTHS.len() => Prop::Mixed,
                other => other,
            },
            stroke_style: prop_of(&styled, |e| e.stroke_style.clone()),
            roughness: prop_of(&styled, |e| e.roughness),
            edges_round: prop_of(&round, |e| e.roundness.is_some()),
            arrow_type: prop_of(&arrows, arrow_type_of),
            start_arrowhead: prop_of(&arrows, |e| e.start_arrowhead.clone()),
            end_arrowhead: prop_of(&arrows, |e| e.end_arrowhead.clone().flatten()),
            font_family: prop_of(&texts, |e| e.font_family),
            font_size: prop_of(&texts, |e| e.font_size),
            text_align: prop_of(&alignable, |e| e.text_align.clone()),
            vertical_align: prop_of(&valign, |e| e.vertical_align.clone()),
            opacity: prop_of(&elements, |e| e.opacity),
            layers: !shapes.is_empty(),
        }
    }

    /// Apply `change` to `ids` and, where Excalidraw does, their bound text. Opacity is left
    /// uncommitted so a slider drag is one undo entry.
    pub fn apply_style(&mut self, ids: &[String], change: StyleChange) -> bool {
        let commit = !matches!(change, StyleChange::Opacity(_));
        let changed = self.apply_style_inner(ids, change);
        if commit && changed {
            self.commit();
        }
        changed
    }

    fn apply_style_inner(&mut self, ids: &[String], change: StyleChange) -> bool {
        let include_text = matches!(
            change,
            StyleChange::StrokeColor(_)
                | StyleChange::Opacity(_)
                | StyleChange::FontFamily(_)
                | StyleChange::FontSize(_)
                | StyleChange::TextAlign(_)
                | StyleChange::VerticalAlign(_)
        );
        let targets: Vec<(String, String)> =
            self.targets(ids, include_text).into_iter().map(|e| (e.id.clone(), e.kind.clone())).collect();
        let mut changed = false;
        // Remember text boxes before a font change so standalone text keeps its anchor.
        let refit = matches!(
            change,
            StyleChange::FontFamily(_)
                | StyleChange::FontSize(_)
                | StyleChange::TextAlign(_)
                | StyleChange::VerticalAlign(_)
        );
        let before: Vec<(String, f64, f64, f64, f64, String)> = if refit {
            targets
                .iter()
                .filter(|(_, kind)| is_text(kind))
                .filter_map(|(id, _)| {
                    self.element(id).map(|e| (e.id.clone(), e.x, e.y, e.width, e.height, e.text_align.clone()))
                })
                .collect()
        } else {
            Vec::new()
        };
        for (id, kind) in &targets {
            let applied = match &change {
                StyleChange::StrokeColor(color) if has_stroke_color(kind) => {
                    let color = color.clone();
                    self.update(id, |e| e.stroke_color = color)
                }
                StyleChange::BackgroundColor(color) if has_background(kind) => {
                    let color = color.clone();
                    self.update(id, |e| e.background_color = color)
                }
                StyleChange::FillStyle(fill) if has_background(kind) => {
                    let fill = fill.clone();
                    self.update(id, |e| e.fill_style = fill)
                }
                StyleChange::StrokeWidth(slot) if has_stroke_width(kind) => {
                    let slot = (*slot).min(STROKE_WIDTHS.len() - 1);
                    let width = if kind == "freedraw" { FREEDRAW_STROKE_WIDTHS[slot] } else { STROKE_WIDTHS[slot] };
                    self.update(id, |e| e.stroke_width = width)
                }
                StyleChange::StrokeStyle(style) if has_stroke_style(kind) => {
                    let style = style.clone();
                    self.update(id, |e| e.stroke_style = style)
                }
                StyleChange::Roughness(r) if has_stroke_style(kind) => {
                    let r = *r;
                    self.update(id, |e| e.roughness = r)
                }
                StyleChange::EdgesRound(round) if can_change_roundness(kind) && kind != "arrow" => {
                    let roundness = roundness_for(kind, *round);
                    self.update(id, |e| e.roundness = roundness)
                }
                StyleChange::ArrowType(kind_arrow) if kind == "arrow" => {
                    let arrow = *kind_arrow;
                    self.update(id, |e| {
                        let was_elbow = e.elbowed;
                        e.elbowed = arrow == ArrowType::Elbow;
                        e.roundness =
                            if arrow == ArrowType::Round { Some(Roundness { kind: 2, value: None }) } else { None };
                        // Elbow arrows are a single segment. Leaving an elbow arrow drops the
                        // generated bend too, the same as `actionChangeArrowType`.
                        if (arrow == ArrowType::Elbow || was_elbow) && e.points.len() > 2 {
                            let first = e.points[0];
                            let last = *e.points.last().unwrap();
                            set_points(e, vec![first, last]);
                        }
                    })
                }
                StyleChange::StartArrowhead(head) if kind == "arrow" => {
                    let head = head.clone();
                    self.update(id, |e| e.start_arrowhead = head)
                }
                StyleChange::EndArrowhead(head) if kind == "arrow" => {
                    let head = head.clone();
                    self.update(id, |e| e.end_arrowhead = Some(head))
                }
                StyleChange::FontFamily(family) if is_text(kind) => {
                    let family = *family;
                    let lh = metrics(family).line_height;
                    self.update(id, |e| {
                        e.font_family = family;
                        e.line_height = Some(lh);
                    })
                }
                StyleChange::FontSize(size) if is_text(kind) => {
                    let size = *size;
                    self.update(id, |e| e.font_size = size)
                }
                StyleChange::TextAlign(align) if is_text(kind) => {
                    let allow = self.element(id).is_some_and(|e| {
                        e.container_id.as_deref().and_then(|c| self.element(c)).is_none_or(|c| c.kind != "arrow")
                    });
                    if allow {
                        let align = align.clone();
                        self.update(id, |e| e.text_align = align)
                    } else {
                        false
                    }
                }
                StyleChange::VerticalAlign(align) if is_text(kind) => {
                    let allow = self.element(id).is_some_and(|e| {
                        e.container_id.as_deref().and_then(|c| self.element(c)).is_some_and(|c| c.kind != "arrow")
                    });
                    if allow {
                        let align = align.clone();
                        self.update(id, |e| e.vertical_align = align)
                    } else {
                        false
                    }
                }
                StyleChange::Opacity(opacity) => {
                    let opacity = opacity.clamp(0.0, 100.0);
                    self.update(id, |e| e.opacity = opacity)
                }
                _ => false,
            };
            changed |= applied;
        }
        if refit {
            self.refit_text(&before);
        }
        changed
    }

    /// Re-measure text after a font or alignment change, and grow a container that no longer fits.
    fn refit_text(&mut self, before: &[(String, f64, f64, f64, f64, String)]) {
        let containers: Vec<String> = before
            .iter()
            .filter_map(|(id, _, _, _, _, _)| self.element(id).and_then(|e| e.container_id.clone()))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        for container in &containers {
            self.redraw_bound_text(container);
        }
        for (id, x, y, w, h, align) in before {
            let Some(el) = self.element(id).cloned() else { continue };
            if el.container_id.is_some() || !el.auto_resize {
                continue;
            }
            let lh = el.line_height.unwrap_or_else(|| metrics(el.font_family).line_height);
            let (nw, nh) = crate::text_edit::measure_text(&el.text, el.font_family, el.font_size, lh);
            let nx = if align == "left" { *x } else { x + (w - nw) / if align == "center" { 2.0 } else { 1.0 } };
            let ny = y + (h - nh) / 2.0;
            self.update(id, |e| {
                e.x = nx;
                e.y = ny;
                e.width = nw;
                e.height = nh;
            });
        }
    }

    /// Selected elements plus, when asked, the text bound to them. Bound text itself is not
    /// listed twice.
    fn targets(&self, ids: &[String], include_bound_text: bool) -> Vec<&Element> {
        let mut out: Vec<&Element> = Vec::new();
        let mut seen = HashSet::new();
        for id in ids {
            let Some(el) = self.element(id).filter(|e| !e.is_deleted) else { continue };
            if seen.insert(el.id.clone()) {
                out.push(el);
            }
            if include_bound_text
                && let Some(text) = self.bound_text(id)
                && seen.insert(text.id.clone())
            {
                out.push(text);
            }
        }
        out
    }

    pub fn change_z_order(&mut self, order: ZOrder) -> bool {
        let moved = self.z_moved_ids();
        if moved.is_empty() {
            return false;
        }
        let before = self.element_ids();
        let mut ids = before.clone();
        let indices = indices_to_move(&ids, &moved, self);
        if indices.is_empty() {
            return false;
        }
        match order {
            ZOrder::SendBackward => shift_groups(&mut ids, &moved, false),
            ZOrder::BringForward => shift_groups(&mut ids, &moved, true),
            ZOrder::SendToBack => move_to_end(&mut ids, &indices, false),
            ZOrder::BringToFront => move_to_end(&mut ids, &indices, true),
        }
        if ids == before {
            return false;
        }
        self.note_order();
        self.permute_ids(&ids);
        self.sync_moved_indices(&moved);
        self.commit()
    }

    fn z_moved_ids(&self) -> HashSet<String> {
        let mut set = HashSet::new();
        for id in self.selection.clone() {
            let Some(el) = self.element(&id).filter(|e| !e.is_deleted).cloned() else { continue };
            set.insert(id.clone());
            if let Some(text) = self.bound_text(&id) {
                set.insert(text.id.clone());
            }
            if matches!(el.kind.as_str(), "frame" | "magicframe") {
                let children: Vec<String> = self
                    .elements()
                    .iter()
                    .filter(|e| !e.is_deleted && e.frame_id.as_deref() == Some(id.as_str()))
                    .map(|e| e.id.clone())
                    .collect();
                for child in children {
                    set.insert(child.clone());
                    if let Some(text) = self.bound_text(&child) {
                        set.insert(text.id.clone());
                    }
                }
            }
        }
        set
    }

    /// Give `moved` fresh fractional keys that sit between their new neighbours, so the `index`
    /// order matches the array. Bound text is in the moved set and stays just after its container.
    fn sync_moved_indices(&mut self, moved: &HashSet<String>) {
        if self.elements().iter().any(|e| e.index.is_none()) {
            self.assign_all_indices();
            return;
        }
        let ids = self.element_ids();
        let mut i = 0;
        while i < ids.len() {
            if !moved.contains(&ids[i]) {
                i += 1;
                continue;
            }
            let start = i;
            while i < ids.len() && moved.contains(&ids[i]) {
                i += 1;
            }
            let lower = if start == 0 { None } else { self.element(&ids[start - 1]).and_then(|e| e.index.clone()) };
            let upper = if i >= ids.len() { None } else { self.element(&ids[i]).and_then(|e| e.index.clone()) };
            let mut prev = lower;
            let mut keys = Vec::new();
            let mut ok = true;
            for _ in start..i {
                match generate_key_between(prev.as_deref(), upper.as_deref()) {
                    Some(key) => {
                        prev = Some(key.clone());
                        keys.push(key);
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                self.assign_all_indices();
                return;
            }
            for (id, key) in ids[start..i].iter().zip(keys) {
                self.update(id, |e| e.index = Some(key));
            }
        }
    }

    fn assign_all_indices(&mut self) {
        let ids = self.element_ids();
        let mut prev = None;
        for id in ids {
            let Some(key) = generate_key_between(prev.as_deref(), None) else { break };
            prev = Some(key.clone());
            self.update(&id, |e| e.index = Some(key));
        }
    }
}

fn stroke_slot(el: &Element) -> usize {
    let table = if el.kind == "freedraw" { &FREEDRAW_STROKE_WIDTHS } else { &STROKE_WIDTHS };
    table.iter().position(|w| (*w - el.stroke_width).abs() < 0.01).unwrap_or(usize::MAX)
}

fn prop_of<T: PartialEq>(elements: &[&Element], f: impl Fn(&Element) -> T) -> Prop<T> {
    let mut values = elements.iter().map(|e| f(e));
    let Some(first) = values.next() else { return Prop::Hidden };
    if values.all(|v| v == first) { Prop::Value(first) } else { Prop::Mixed }
}

fn indices_to_move(ids: &[String], moved: &HashSet<String>, doc: &Document) -> Vec<usize> {
    let mut selected = Vec::new();
    let mut deleted = Vec::new();
    let mut expect_deleted = None;
    for (index, id) in ids.iter().enumerate() {
        let is_deleted = doc.element(id).is_some_and(|e| e.is_deleted);
        if moved.contains(id) {
            selected.append(&mut deleted);
            selected.push(index);
            expect_deleted = Some(index + 1);
        } else if is_deleted && expect_deleted == Some(index) {
            expect_deleted = Some(index + 1);
            deleted.push(index);
        } else {
            deleted.clear();
        }
    }
    selected
}

fn groups_of(indices: &[usize]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=indices.len() {
        if i == indices.len() || indices[i] != indices[i - 1] + 1 {
            out.push(indices[start]..indices[i - 1] + 1);
            start = i;
        }
    }
    out
}

/// Move each contiguous selected run one step. `forward` is towards the front of the drawing.
/// Groups are found again after every move, so a later run is not indexed into a stale array.
fn shift_groups(ids: &mut Vec<String>, moved: &HashSet<String>, forward: bool) {
    let mut stuck: HashSet<String> = HashSet::new();
    loop {
        let indices: Vec<usize> =
            ids.iter().enumerate().filter(|(_, id)| moved.contains(*id)).map(|(i, _)| i).collect();
        let mut runs = groups_of(&indices);
        if forward {
            runs.reverse();
        }
        let Some(run) = runs.into_iter().find(|run| ids[run.clone()].iter().any(|id| !stuck.contains(id))) else {
            break;
        };
        let boundary = if forward { run.end - 1 } else { run.start };
        let Some(target) = neighbor_index(ids, boundary, forward) else {
            stuck.extend(ids[run].iter().cloned());
            continue;
        };
        let chunk: Vec<String> = ids[run.clone()].to_vec();
        let next = if forward {
            let displaced: Vec<String> = ids[run.end..=target].to_vec();
            let mut next = Vec::new();
            next.extend(ids[..run.start].iter().cloned());
            next.extend(displaced);
            next.extend(chunk);
            next.extend(ids[target + 1..].iter().cloned());
            next
        } else {
            let displaced: Vec<String> = ids[target..run.start].to_vec();
            let mut next = Vec::new();
            next.extend(ids[..target].iter().cloned());
            next.extend(chunk);
            next.extend(displaced);
            next.extend(ids[run.end..].iter().cloned());
            next
        };
        if next == *ids {
            stuck.extend(ids[run].iter().cloned());
            continue;
        }
        *ids = next;
    }
}

fn move_to_end(ids: &mut Vec<String>, indices: &[usize], front: bool) {
    let moved: HashSet<usize> = indices.iter().copied().collect();
    let mut taken = Vec::new();
    let mut rest = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        if moved.contains(&i) {
            taken.push(id.clone());
        } else {
            rest.push(id.clone());
        }
    }
    *ids = if front { rest.into_iter().chain(taken).collect() } else { taken.into_iter().chain(rest).collect() };
}

/// The next element in the direction of the move. Bound text is already part of the moved run,
/// so stepping one element hops a container and its label together.
fn neighbor_index(ids: &[String], boundary: usize, forward: bool) -> Option<usize> {
    if forward { (boundary + 1 < ids.len()).then_some(boundary + 1) } else { boundary.checked_sub(1) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Modifiers, Point, ShapeTool, TextTarget};

    const NO: Modifiers = Modifiers { shift: false, alt: false, ctrl: false };

    fn shape(doc: &mut Document, tool: ShapeTool, x: f64, y: f64) -> String {
        let g = doc.begin_create(tool, Point::new(x, y), 1.0, NO);
        doc.update_create(&g, Point::new(x + 120.0, y + 80.0), None, 1.0, NO);
        doc.finish_create(g, 1.0, NO).unwrap()
    }

    #[test]
    fn stroke_colour_paints_the_bound_text_and_undoes_in_one_step() {
        let mut doc = Document::new();
        let id = shape(&mut doc, ShapeTool::Rectangle, 0.0, 0.0);
        let edit = doc.begin_text_edit(TextTarget::InContainer(id.clone())).unwrap();
        doc.finish_text_edit(edit, "Hello");
        let text = doc.bound_text(&id).unwrap().id.clone();
        doc.set_selection(std::slice::from_ref(&id));
        assert!(doc.apply_style(std::slice::from_ref(&id), StyleChange::StrokeColor("#e03131".into())));
        assert_eq!(doc.element(&id).unwrap().stroke_color, "#e03131");
        assert_eq!(doc.element(&text).unwrap().stroke_color, "#e03131");
        doc.undo();
        assert_eq!(doc.element(&id).unwrap().stroke_color, "#1e1e1e");
        assert_eq!(doc.element(&text).unwrap().stroke_color, "#1e1e1e");
    }

    #[test]
    fn font_size_rewraps_bound_text_and_can_grow_the_container() {
        let mut doc = Document::new();
        let id = shape(&mut doc, ShapeTool::Rectangle, 0.0, 0.0);
        let edit = doc.begin_text_edit(TextTarget::InContainer(id.clone())).unwrap();
        doc.finish_text_edit(edit, "a label long enough to wrap when the font grows");
        let before_h = doc.element(&id).unwrap().height;
        let text = doc.bound_text(&id).unwrap().id.clone();
        doc.set_selection(std::slice::from_ref(&id));
        assert!(doc.apply_style(std::slice::from_ref(&id), StyleChange::FontSize(36.0)));
        let text_el = doc.element(&text).unwrap();
        assert_eq!(text_el.font_size, 36.0);
        assert!(text_el.text.contains('\n') || doc.element(&id).unwrap().height >= before_h);
        doc.undo();
        assert_eq!(doc.element(&text).unwrap().font_size, 20.0);
    }

    #[test]
    fn a_mixed_selection_highlights_nothing() {
        let mut doc = Document::new();
        let a = shape(&mut doc, ShapeTool::Rectangle, 0.0, 0.0);
        let b = shape(&mut doc, ShapeTool::Rectangle, 200.0, 0.0);
        doc.set_selection(std::slice::from_ref(&a));
        doc.apply_style(std::slice::from_ref(&a), StyleChange::StrokeColor("#e03131".into()));
        doc.set_selection(&[a.clone(), b.clone()]);
        let panel = doc.style_of(&[a, b]);
        assert_eq!(panel.stroke_color, Prop::Mixed);
        assert!(matches!(panel.stroke_width, Prop::Value(2)));
    }

    #[test]
    fn new_elements_use_the_creation_style() {
        let mut doc = Document::new();
        let style = ItemStyle {
            stroke_color: "#2f9e44".into(),
            background_color: "#b2f2bb".into(),
            fill_style: "hachure".into(),
            stroke_width: 4.0,
            stroke_style: "dashed".into(),
            roughness: 0.0,
            edges_round: false,
            font_family: text::NUNITO,
            font_size: 28.0,
            arrow_type: ArrowType::Sharp,
            end_arrowhead: Some("dot".into()),
            ..ItemStyle::default()
        };
        doc.set_creation_style(style);
        let id = shape(&mut doc, ShapeTool::Rectangle, 0.0, 0.0);
        let el = doc.element(&id).unwrap();
        assert_eq!(el.stroke_color, "#2f9e44");
        assert_eq!(el.background_color, "#b2f2bb");
        assert_eq!(el.fill_style, "hachure");
        assert_eq!(el.stroke_width, 4.0);
        assert_eq!(el.stroke_style, "dashed");
        assert_eq!(el.roughness, 0.0);
        assert!(el.roundness.is_none());
        let arrow = shape(&mut doc, ShapeTool::Arrow, 0.0, 200.0);
        let arrow = doc.element(&arrow).unwrap();
        assert!(arrow.roundness.is_none() && !arrow.elbowed);
        assert_eq!(arrow.end_arrowhead.as_ref().and_then(|h| h.as_deref()), Some("dot"));
        let edit = doc.begin_text_edit(TextTarget::New { at: Point::new(10.0, 10.0) }).unwrap();
        doc.finish_text_edit(edit, "Hi");
        let text = doc.elements().iter().find(|e| e.kind == "text").unwrap();
        assert_eq!(text.font_family, text::NUNITO);
        assert_eq!(text.font_size, 28.0);
        assert_eq!(text.stroke_color, "#2f9e44");
    }

    #[test]
    fn an_opacity_drag_is_one_undo_entry() {
        let mut doc = Document::new();
        let id = shape(&mut doc, ShapeTool::Ellipse, 0.0, 0.0);
        doc.set_selection(std::slice::from_ref(&id));
        doc.apply_style(std::slice::from_ref(&id), StyleChange::Opacity(40.0));
        doc.apply_style(std::slice::from_ref(&id), StyleChange::Opacity(70.0));
        assert!(doc.has_pending_changes());
        doc.commit();
        assert_eq!(doc.element(&id).unwrap().opacity, 70.0);
        doc.undo();
        assert_eq!(doc.element(&id).unwrap().opacity, 100.0);
    }

    #[test]
    fn z_order_keeps_bound_text_above_its_container_and_undoes() {
        let mut doc = Document::new();
        let back = shape(&mut doc, ShapeTool::Rectangle, 0.0, 0.0);
        let edit = doc.begin_text_edit(TextTarget::InContainer(back.clone())).unwrap();
        doc.finish_text_edit(edit, "label");
        let text = doc.bound_text(&back).unwrap().id.clone();
        let front = shape(&mut doc, ShapeTool::Ellipse, 40.0, 40.0);
        doc.set_selection(std::slice::from_ref(&back));
        assert!(doc.change_z_order(ZOrder::BringToFront));
        let order = doc.element_ids();
        let (bi, ti, fi) = (
            order.iter().position(|id| id == &back).unwrap(),
            order.iter().position(|id| id == &text).unwrap(),
            order.iter().position(|id| id == &front).unwrap(),
        );
        assert!(fi < bi && bi < ti, "container then its text, both in front: {order:?}");
        let indices: Vec<&str> = order.iter().filter_map(|id| doc.element(id).unwrap().index.as_deref()).collect();
        assert!(indices.windows(2).all(|w| w[0] < w[1]), "indices stay ordered: {indices:?}");
        doc.undo();
        let order = doc.element_ids();
        assert!(order.iter().position(|id| id == &back) < order.iter().position(|id| id == &front));
    }

    #[test]
    fn arrowheads_and_arrow_type_change() {
        let mut doc = Document::new();
        let id = shape(&mut doc, ShapeTool::Arrow, 0.0, 0.0);
        doc.set_selection(std::slice::from_ref(&id));
        doc.apply_style(std::slice::from_ref(&id), StyleChange::StartArrowhead(Some("circle".into())));
        doc.apply_style(std::slice::from_ref(&id), StyleChange::ArrowType(ArrowType::Elbow));
        let el = doc.element(&id).unwrap();
        assert_eq!(el.start_arrowhead.as_deref(), Some("circle"));
        assert!(el.elbowed && el.roundness.is_none());
        doc.apply_style(std::slice::from_ref(&id), StyleChange::ArrowType(ArrowType::Sharp));
        assert!(!doc.element(&id).unwrap().elbowed && doc.element(&id).unwrap().roundness.is_none());
    }

    #[test]
    fn canvas_background_is_saved_and_undoes() {
        let mut doc = Document::new();
        assert!(doc.set_view_background("#fffce8"));
        assert_eq!(doc.view_background(), "#fffce8");
        assert!(doc.serialize().unwrap().contains("#fffce8"));
        doc.undo();
        assert_eq!(doc.view_background(), "#ffffff");
    }

    #[test]
    fn text_tool_panel_hides_shape_sections_and_a_shape_hides_the_font() {
        let style = ItemStyle::default();
        let text = style.panel(StyleSubject::Text);
        assert!(matches!(text.font_size, Prop::Value(size) if size == 20.0));
        assert!(matches!(text.background_color, Prop::Hidden));
        assert!(matches!(text.stroke_width, Prop::Hidden));
        let rect = style.panel(StyleSubject::Rectangle);
        assert!(matches!(rect.font_family, Prop::Hidden));
        assert!(matches!(rect.edges_round, Prop::Value(true)));
        assert!(matches!(rect.fill_style, Prop::Hidden), "transparent background hides fill");
    }
}
