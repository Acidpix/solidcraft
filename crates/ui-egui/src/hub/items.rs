//! The Hub panel's list: its folders and designs in each of the four views, on their way to their
//! places when the view, the folder or the search changes.

use std::collections::HashMap;

use egui::{Align2, FontId, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use solidcraft_theme::Tokens;

use super::mock::{self, Form, Kind, Node, Saved, Sync};
use super::{Act, HubState, UPLOAD_S, View, animated, details, name_error, name_field};
use crate::SolveApp;
use crate::ui_kit::{self, FileRow, Item, Menu, PartCard, PartCardSize, PartFace, PreviewArt, SyncState};

/// The room the list keeps clear on the right for its scroll bar.
pub(super) const SCROLL_BAR: f32 = 10.0;

/// Seconds: an item's move to its place, the delay between one item and the next (up to
/// [`STAGGERED`] of them), and how long a new item stays lit.
const MOVE_S: f32 = 0.26;
const STAGGER_S: f32 = 0.016;
const STAGGERED: usize = 14;
const FLASH_S: f32 = 1.4;

/// What an item needs to be drawn, whichever view draws it.
struct Face {
    art: Option<PreviewArt>,
    selected: bool,
    /// How far an upload has come, 0 to 1.
    upload: Option<f32>,
    /// Waiting for the running synchronisation, or being opened.
    busy: bool,
    renaming: bool,
    /// Where a search found it, else what a folder holds, or who saved a design and when.
    detail: String,
    /// Why it can't be put in the open design; `None` when it can.
    no_insert: Option<String>,
}

pub(super) fn show(app: &mut SolveApp, hub: &mut HubState, ui: &mut Ui, now: f64) -> Option<Act> {
    let ctx = ui.ctx().clone();
    let t = Tokens::get();
    if hub.motion.as_ref().is_some_and(|m| (now - m.start) as f32 > MOVE_S + STAGGER_S * STAGGERED as f32) || !animated(&ctx) {
        hub.motion = None;
    }
    if hub.flash.is_some_and(|(_, at)| (now - at) as f32 > FLASH_S) {
        hub.flash = None;
    }
    let width = (ui.available_width() - SCROLL_BAR).max(1.0);
    let (places, height) = hub.layout(width);
    if places.is_empty() {
        nothing_here(hub, ui);
        hub.places.clear();
        return None;
    }
    let view = hub.shown_view();
    let mut act = None;
    // Each folder keeps its own scroll position; the tree has one for the whole hub.
    let salt = ("sc_hub_list", hub.active, hub.folder.filter(|_| view != View::Tree));
    egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
        let (list, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let mut drawn = HashMap::with_capacity(places.len());
        for (i, place) in places.iter().enumerate() {
            let (rect, opacity) = match &hub.motion {
                None => (place.rect, 1.0),
                Some(motion) => {
                    let late = i.min(STAGGERED) as f32 * STAGGER_S;
                    let p = solidcraft_theme::panel_motion_ease(((now - motion.start) as f32 - late) / MOVE_S);
                    match motion.from.get(&place.id) {
                        Some(from) => (from.lerp_towards(&place.rect, p), 1.0),
                        None => (place.rect.translate(vec2(motion.shift * (1.0 - p), 0.0)), p),
                    }
                }
            };
            drawn.insert(place.id, rect);
            let rect = rect.translate(list.min.to_vec2());
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let Some(node) = hub.hub().and_then(|h| h.node(place.id)).cloned() else { continue };
            let face = face(app, hub, &ctx, &node, now);
            let mut cell = ui.new_child(UiBuilder::new().id_salt(("sc_hub_item", hub.active, node.id)).max_rect(rect));
            cell.multiply_opacity(opacity);
            let asked = match view {
                View::Large => large_row(hub, &mut cell, rect, &node, &face, now),
                View::Compact => tree_row(hub, &mut cell, rect, &node, &face, 0, false, now),
                View::Grid => card(hub, &mut cell, rect, &node, &face, now),
                View::Tree => tree_row(hub, &mut cell, rect, &node, &face, place.depth, true, now),
            };
            act = act.take().or(asked);
            if let Some((_, at)) = hub.flash.filter(|(id, _)| *id == node.id) {
                let left = 1.0 - solidcraft_theme::panel_motion_ease((now - at) as f32 / FLASH_S);
                let ink = t.accent.gamma_multiply(left);
                cell.painter().rect(rect, t.radius_md, ink.gamma_multiply(0.22), Stroke::new(1.5, ink), StrokeKind::Inside);
            }
            crate::scenario::publish_target(&format!("hub:item:{}", node.name), rect.intersect(ui.clip_rect()));
        }
        hub.places = drawn;
    });
    act
}

fn face(app: &mut SolveApp, hub: &HubState, ctx: &egui::Context, node: &Node, now: f64) -> Face {
    let art = match node.kind {
        Kind::Design { sample: Some(i), .. } => crate::home::sample_art(app, ctx, i),
        Kind::Design { sample: None, .. } => hub.pictures.get(&(hub.active, node.id)).map(|textures| textures.art()),
        Kind::Folder | Kind::Drawing { .. } => None,
    };
    let detail = match hub.hub() {
        Some(active) if hub.query().is_some() => {
            let names: Vec<&str> = active.path(node.parent).into_iter().filter_map(|id| active.node(id)).map(|n| n.name.as_str()).collect();
            if names.is_empty() { active.name.to_string() } else { names.join(" › ") }
        }
        Some(active) if node.is_folder() => match active.files_in(node.id) {
            1 => tr!("hub.files_one").to_string(),
            n => tr!("hub.files", n = &n.to_string()),
        },
        _ => node.latest().map(|v| format!("v{} · {} · {}", v.number, author(v.author), saved(v.saved))).unwrap_or_default(),
    };
    let no_insert = match node.kind {
        Kind::Design { sample: None, .. } => Some(tr!("hub.insert_itself").to_string()),
        _ if app.home.open => Some(tr!("hub.insert_needs_design").to_string()),
        _ => None,
    };
    Face {
        art,
        selected: hub.selected == Some(node.id),
        upload: hub.uploads.iter().find(|(id, _)| *id == node.id).map(|(_, at)| ((now - at) / UPLOAD_S).clamp(0.0, 1.0) as f32),
        busy: hub.sync.as_ref().is_some_and(|run| run.queue.contains(&node.id)) || hub.opening.as_ref().is_some_and(|o| o.node == node.id),
        renaming: hub.edit.as_ref().is_some_and(|e| e.node == Some(node.id)),
        detail,
        no_insert,
    }
}

/// An author's name, or the panel's word for the person using the app.
pub(super) fn author(name: &'static str) -> &'static str {
    if name == mock::ME { tr!("hub.you") } else { name }
}

/// What a file is, in words.
pub(super) fn kind_name(node: &Node) -> &'static str {
    match node.kind {
        Kind::Design { form: Form::Part, .. } => tr!("hub.kind_part"),
        Kind::Design { form: Form::Assembly, .. } => tr!("hub.kind_assembly"),
        Kind::Design { form: Form::Unified, .. } => tr!("hub.kind_unified"),
        Kind::Drawing { .. } => tr!("hub.kind_drawing"),
        Kind::Folder => tr!("hub.kind_folder"),
    }
}

pub(super) fn kind_icon(node: &Node) -> &'static str {
    match node.kind {
        Kind::Design { form: Form::Part, .. } => "body",
        Kind::Design { form: Form::Assembly, .. } => "component",
        Kind::Design { form: Form::Unified, .. } => "box",
        Kind::Drawing { .. } => "drawing_base_view",
        Kind::Folder => "folder",
    }
}

/// When a design was last saved; nothing for a folder.
fn last_saved(node: &Node) -> String {
    node.latest().map(|v| saved(v.saved)).unwrap_or_default()
}

pub(super) fn saved(saved: Saved) -> String {
    match saved {
        Saved::Now => tr!("hub.just_now").to_string(),
        Saved::On(day, month) => {
            let month = solidcraft_ui_text::tr_by_id(&format!("home.month_{month:02}")).to_string();
            tr!("home.short_date", day = &day.to_string(), month = &month)
        }
    }
}

/// The menu on an item's right button.
fn menu_items(node: &Node, face: &Face) -> Vec<Item> {
    let item = |id: &str, label: &str, icon: &str| Item::action(id, label, icon).alias(id);
    let open = item("hub:menu_open", tr!("hub.open"), "open");
    let copy = item("hub:menu_copy", tr!("hub.copy"), "copy");
    let rename = item("hub:menu_rename", tr!("hub.rename"), "rename");
    let delete = item("hub:menu_delete", tr!("hub.delete"), "delete");
    if node.is_folder() {
        return vec![open, Item::sep(), copy, rename, Item::sep(), delete];
    }
    let mut items = vec![open];
    let design = matches!(node.kind, Kind::Design { .. });
    if design {
        items.push(item("hub:menu_insert", tr!("hub.insert"), "import").off_because(face.no_insert.clone()));
    }
    items.push(item("hub:menu_details", tr!("hub.details"), "document_browser"));
    items.push(Item::sep());
    let behind = (node.sync == Sync::ToReceive).then(|| tr!("hub.version_behind").to_string());
    items.push(item("hub:menu_version", tr!("hub.new_version"), "save").off_because(behind));
    if design {
        items.push(item("hub:menu_drawing", tr!("hub.create_drawing"), "drawing_base_view"));
    }
    items.extend([Item::sep(), copy, item("hub:menu_move", tr!("hub.move"), "move"), rename, Item::sep(), delete]);
    items
}

fn picked(node: &Node, item: Option<Item>) -> Option<Act> {
    match item?.id.as_str() {
        "hub:menu_open" if node.is_folder() => Some(Act::Show(Some(node.id))),
        "hub:menu_open" => Some(Act::Open(node.id)),
        "hub:menu_insert" => Some(Act::Insert(node.id)),
        "hub:menu_details" => Some(Act::Details(node.id)),
        "hub:menu_version" => Some(Act::NewVersion(node.id)),
        "hub:menu_drawing" => Some(Act::CreateDrawing(node.id)),
        "hub:menu_copy" => Some(Act::Carry(node.id, false)),
        "hub:menu_move" => Some(Act::Carry(node.id, true)),
        "hub:menu_rename" => Some(Act::Rename(node.id)),
        "hub:menu_delete" => Some(Act::Delete(node.id)),
        _ => None,
    }
}

/// What a click on an item asks for: a folder shows what it holds, a design is selected and a
/// double click opens it, as in the parts library. The right button has the item's menu.
fn clicks(response: &Response, node: &Node, face: &Face) -> Option<Act> {
    if let Some(act) = picked(node, Menu::context_items(response, &menu_items(node, face))) {
        return Some(act);
    }
    if node.is_folder() {
        return response.clicked().then_some(Act::Show(Some(node.id)));
    }
    if response.double_clicked() {
        return Some(Act::Open(node.id));
    }
    response.clicked().then_some(Act::Select(node.id))
}

/// The button at the end of a design's row that opens the design's card.
fn arrow(hub: &mut HubState, ui: &mut Ui, item: Rect, rect: Rect, node: &Node) -> Option<Act> {
    let response = ui_kit::icon_button_at(ui, rect, "chevron", tr!("hub.details"));
    crate::scenario::publish_target(&format!("hub:more:{}", node.name), rect);
    // The click that closes the card is the button's: the card is not drawn to take it as well.
    if response.clicked() { Some(Act::Details(node.id)) } else { details::show(hub, &response, item, node) }
}

/// How a design stands with the hub, as the kit's mark at `centre`; `backed` sets it on a disc,
/// over a picture.
fn sync_mark(ui: &Ui, centre: Pos2, node: &Node, face: &Face, backed: bool) {
    if node.is_folder() {
        return;
    }
    let (state, tip) = if face.busy || face.upload.is_some() {
        (SyncState::Busy, tr!("hub.syncing"))
    } else {
        match node.sync {
            Sync::Synced => (SyncState::Synced, tr!("hub.synced")),
            Sync::ToSend => (SyncState::ToSend, tr!("hub.to_send")),
            Sync::ToReceive => (SyncState::ToReceive, tr!("hub.to_receive")),
        }
    };
    ui_kit::sync_mark(ui, Id::unique(("sc_hub_mark", node.id)), centre, state, tip, backed);
}

/// An upload's progress, the kit's bar along the bottom of `rect`.
fn progress(ui: &mut Ui, rect: Rect, fraction: Option<f32>) {
    let Some(fraction) = fraction else { return };
    let bar = rect.with_min_y(rect.bottom() - Tokens::get().space_6);
    let mut strip = ui.new_child(UiBuilder::new().id_salt("sc_hub_progress").max_rect(bar));
    ui_kit::progress(&mut strip, "hub_upload", fraction);
}

/// The field that renames the item, in `rect`, with what is wrong with the name under it.
fn rename(hub: &mut HubState, ui: &mut Ui, rect: Rect, now: f64) {
    let t = Tokens::get();
    let field = Rect::from_center_size(rect.center(), vec2(rect.width(), t.control_height));
    if let Some(error) = hub.edit.as_ref().and_then(|e| e.error) {
        let at = field.left_bottom() + vec2(0.0, t.space_2);
        ui.painter().text(at, Align2::LEFT_TOP, name_error(error), FontId::proportional(t.font_small), t.form_error);
    }
    name_field(hub, ui, field, "", now);
}

fn large_row(hub: &mut HubState, ui: &mut Ui, rect: Rect, node: &Node, face: &Face, now: f64) -> Option<Act> {
    let t = Tokens::get();
    let folder = node.is_folder();
    let more = Rect::from_center_size(pos2(rect.right() - t.space_16, rect.center().y), Vec2::splat(t.form_close_size));
    let mark = pos2(more.left() - t.space_10, rect.center().y);
    let row = FileRow {
        name: if face.renaming { "" } else { &node.name },
        detail: &face.detail,
        folder,
        picture: face.art,
        icon: kind_icon(node),
        selected: face.selected,
        progress: face.upload,
        trailing: if folder { 0.0 } else { rect.right() - mark.x },
        accent: accent(),
    };
    let out = ui_kit::file_row(ui, Id::unique(("sc_hub_row", hub.active, node.id)), rect, &row);
    let act = clicks(&out.response, node, face);
    if face.renaming {
        rename(hub, ui, out.name, now);
    }
    sync_mark(ui, mark, node, face, false);
    // A folder has only its right-click menu.
    let asked = if folder { None } else { arrow(hub, ui, rect, more, node) };
    act.or(asked)
}

fn card(hub: &mut HubState, ui: &mut Ui, rect: Rect, node: &Node, face: &Face, now: f64) -> Option<Act> {
    let t = Tokens::get();
    let size = PartCardSize::Medium;
    let part = if node.is_folder() { PartFace::Folder { count: &face.detail } } else { PartFace::Part { picture: face.art, badge: None } };
    let shown = if face.renaming { "" } else { node.name.as_str() };
    let card = PartCard { name: shown, face: part, size, width: rect.width(), selected: face.selected, dragging: false, accent: accent() };
    let response = ui_kit::part_card(ui, card);
    let act = clicks(&response, node, face);
    let picture = rect.with_max_y(rect.top() + size.picture());
    if face.renaming {
        rename(hub, ui, rect.with_min_y(picture.bottom()), now);
    }
    sync_mark(ui, picture.right_top() + vec2(-t.space_12, t.space_12), node, face, true);
    if matches!(node.kind, Kind::Drawing { .. }) {
        crate::icons::paint_icon(ui.painter(), Rect::from_center_size(picture.center(), Vec2::splat(56.0)), kind_icon(node), 1.0);
    }
    progress(ui, picture.shrink(1.0), face.upload);
    let asked = details::show(hub, &response, rect, node);
    act.or(asked)
}

/// A row of the compact list, or of the tree at `depth` (`tree`), where a folder folds.
fn tree_row(hub: &mut HubState, ui: &mut Ui, rect: Rect, node: &Node, face: &Face, depth: usize, tree: bool, now: f64) -> Option<Act> {
    let t = Tokens::get();
    let folder = node.is_folder();
    let mark = pos2(rect.right() - t.space_10, rect.center().y);
    let end = mark.x - t.space_10;
    let handle = format!("hub:{}", node.name);
    let secondary = if folder || hub.query().is_some() { face.detail.clone() } else { last_saved(node) };
    let row = ui_kit::Row {
        depth,
        compact: !tree,
        fold: (tree && folder).then(|| hub.unfolded.contains(&node.id)),
        icon: kind_icon(node),
        icon_ink: folder.then_some(accent().color),
        label: if face.renaming { "" } else { &node.name },
        handle: Some(&handle),
        name: true,
        // In the tree, the folder shown is where Upload and New folder put things.
        selected: face.selected || (tree && folder && hub.selected.is_none() && hub.folder == Some(node.id)),
        secondary: &secondary,
        ..Default::default()
    };
    // The sync marks have a column of their own at the right.
    let mut line = ui.new_child(UiBuilder::new().id_salt("row").max_rect(rect.with_max_x(end)));
    let out = ui_kit::tree_row(&mut line, Id::unique(("sc_hub_tree", hub.active, node.id)), &row);
    let mut act = out.resp.as_ref().and_then(|response| clicks(response, node, face));
    if tree && folder && (out.fold || out.clicked) {
        hub.show_folder(Some(node.id), now);
        act = Some(Act::Fold(node.id));
    }
    if face.renaming {
        let left = out.label_left.unwrap_or(rect.left() + t.space_24 * 2.0);
        rename(hub, ui, Rect::from_min_max(pos2(left, rect.top()), pos2(end, rect.bottom())), now);
    }
    sync_mark(ui, mark, node, face, false);
    progress(ui, rect, face.upload);
    let asked = out.resp.as_ref().and_then(|response| details::show(hub, response, rect, node));
    act.or(asked)
}

/// The accent folders and selections take: the model workspace's.
fn accent() -> solidcraft_theme::TabAccent {
    crate::workspace::tab_accent(&Tokens::get(), "MODEL")
}

/// An empty folder, or a search that found nothing.
fn nothing_here(hub: &HubState, ui: &mut Ui) {
    let text = if hub.query().is_some() { tr!("hub.no_match") } else { tr!("hub.empty") };
    ui.add_space(Tokens::get().space_8);
    ui_kit::empty_box(ui, "hub_empty", text);
}
