//! The card the button at the end of a design's row opens: what the design is, who saved it last,
//! its versions, the designs it uses and its drawings.

use egui::{FontId, Id, Rect, RectAlign, Response, Sense, Ui, UiBuilder, pos2, vec2};
use solidcraft_theme::Tokens;

use super::items::{author, kind_icon, kind_name, saved};
use super::mock::{Node, NodeId};
use super::{Act, HubState};
use crate::ui_kit::{self, Container, PageSwitch, Surface};

const WIDTH: f32 = 324.0;
const HEAD: f32 = 92.0;
const TABS: f32 = 34.0;
const LIST: f32 = 164.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Versions,
    Uses,
    Drawings,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Versions, Tab::Uses, Tab::Drawings];
}

/// The card shown: whose it is, and its tab.
pub(super) struct Details {
    pub node: NodeId,
    pub tab: Tab,
}

/// The card of `node` by its `item`, when it is the one open.
pub(super) fn show(hub: &mut HubState, anchor: &Response, item: Rect, node: &Node) -> Option<Act> {
    let mut tab = hub.details.as_ref().filter(|d| d.node == node.id).map(|d| d.tab)?;
    let t = Tokens::get();
    let ctx = anchor.ctx.clone();
    let full = HEAD + TABS + LIST;
    let frame = Container::menu_frame().inner_margin(egui::Margin::ZERO);
    // Under the item where the window has room for the whole card, else over it.
    let below = ctx.content_rect().bottom() - item.bottom() >= full + t.space_4 + t.space_8;
    let align = if below { RectAlign::BOTTOM_END } else { RectAlign::TOP_END };
    let mut open = true;
    let mut act = None;
    Container::new(&ctx, Surface::Popup)
        .menu(anchor)
        .anchor(item)
        .open_bool(&mut open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(align)
        .align_alternatives(&[])
        .gap(t.space_4)
        .width(WIDTH)
        .frame(frame)
        .show(|ui| {
            let (card, _) = ui.allocate_exact_size(vec2(WIDTH, full), Sense::hover());
            crate::scenario::publish_rect("hub:details", card);
            head(ui, card.with_max_y(card.top() + HEAD), node);
            let strip = Rect::from_min_size(pos2(card.left(), card.top() + HEAD), vec2(WIDTH, TABS)).shrink2(vec2(t.space_14, 0.0));
            tabs(hub, ui, strip, node, &mut tab);
            let list = Rect::from_min_max(pos2(card.left() + t.space_8, strip.bottom() + t.space_4), card.max - egui::Vec2::splat(t.space_6));
            let mut inner = ui.new_child(UiBuilder::new().id_salt(("sc_hub_details_list", tab as u8)).max_rect(list));
            inner.set_clip_rect(list.intersect(ui.clip_rect()));
            act = match tab {
                Tab::Versions => {
                    versions(&mut inner, node);
                    None
                }
                Tab::Uses => links(hub, &mut inner, &node.uses, tr!("hub.uses_none")),
                Tab::Drawings => links(hub, &mut inner, &drawings(hub, node), tr!("hub.drawings_none")),
            };
        });
    match &mut hub.details {
        Some(details) if open && act.is_none() => details.tab = tab,
        _ => hub.details = None,
    }
    act
}

fn drawings(hub: &HubState, node: &Node) -> Vec<NodeId> {
    hub.hub().map(|h| h.drawings_of(node.id)).unwrap_or_default()
}

/// The name, what it is, and who saved it last.
fn head(ui: &Ui, rect: Rect, node: &Node) {
    let t = Tokens::get();
    let inner = rect.shrink2(vec2(t.space_14, t.space_12));
    let line = |top: f32, height: f32| Rect::from_min_size(inner.min + vec2(0.0, top), vec2(inner.width(), height));
    ui_kit::paint_text(ui, line(0.0, 22.0), &node.name, ui_kit::type_face::semibold(t.font_heading + 2.0), t.text, false);
    let kind = line(24.0, 18.0);
    let icon = Rect::from_center_size(pos2(kind.left() + 7.0, kind.center().y), egui::Vec2::splat(14.0));
    crate::icons::paint_icon(ui.painter(), icon, kind_icon(node), 1.0);
    ui_kit::paint_text(ui, kind.with_min_x(kind.left() + 20.0), kind_name(node), FontId::proportional(t.font_label), t.text_dim, false);
    if let Some(last) = node.latest() {
        let text = tr!("hub.last_saved", when = &saved(last.saved), who = author(last.author));
        ui_kit::paint_text(ui, line(48.0, 18.0), &text, FontId::proportional(t.font_label), t.text, false);
    }
}

/// Versions, Uses and Drawings, each with how many there are: the kit's page switch.
fn tabs(hub: &HubState, ui: &mut Ui, strip: Rect, node: &Node, tab: &mut Tab) {
    let labels = [tr!("hub.versions"), tr!("hub.uses"), tr!("hub.drawings")];
    let counts = [node.versions.len(), node.uses.len(), drawings(hub, node).len()];
    let targets = ["hub:tab_versions", "hub:tab_uses", "hub:tab_drawings"];
    let mut picked = Tab::ALL.iter().position(|t| t == tab).unwrap_or(0);
    let mut row = ui.new_child(UiBuilder::new().id_salt("sc_hub_tabs").max_rect(strip).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if PageSwitch::new("sc_hub_tabs", &labels).counts(&counts).targets(&targets).show(&mut row, &mut picked)
        && let Some(next) = Tab::ALL.get(picked)
    {
        *tab = *next;
    }
}

/// Every version, the newest first: what was written about it, its number, who saved it and when.
fn versions(ui: &mut Ui, node: &Node) {
    egui::ScrollArea::vertical().id_salt("sc_hub_versions").auto_shrink([false, false]).show(ui, |ui| {
        for (row, version) in node.versions.iter().rev().enumerate() {
            let number = format!("v{}", version.number);
            let by = format!("{} · {}", author(version.author), saved(version.saved));
            let row = ui_kit::Row {
                icon: kind_icon(node),
                label: version.note,
                name: true,
                subtitle: &by,
                count: &number,
                secondary: if row == 0 { tr!("hub.current") } else { "" },
                ..Default::default()
            };
            ui_kit::tree_row(ui, Id::unique(("sc_hub_version", node.id, version.number)), &row);
        }
    });
}

/// Other designs or drawings, each a click from being opened, or what to say when there are none.
fn links(hub: &HubState, ui: &mut Ui, ids: &[NodeId], none: &str) -> Option<Act> {
    let nodes: Vec<&Node> = ids.iter().filter_map(|id| hub.hub()?.node(*id)).collect();
    if nodes.is_empty() {
        ui_kit::empty_box(ui, "hub_details_none", none);
        return None;
    }
    let mut act = None;
    egui::ScrollArea::vertical().id_salt("sc_hub_links").auto_shrink([false, false]).show(ui, |ui| {
        for node in nodes {
            let version = node.latest().map(|v| format!("v{}", v.number)).unwrap_or_default();
            let row = ui_kit::Row { compact: true, icon: kind_icon(node), label: &node.name, name: true, secondary: &version, ..Default::default() };
            let out = ui_kit::tree_row(ui, Id::unique(("sc_hub_link", node.id)), &row);
            if let Some(rect) = out.rect {
                crate::scenario::publish_target(&format!("hub:link:{}", node.name), rect);
            }
            if out.clicked {
                act = Some(Act::Open(node.id));
            }
        }
    });
    act
}
