//! The touch bar (the port of `touch-bar.ts` and touch.css `.touch-bar`): on a touch screen, the
//! pad's bindings of the moment as buttons along the foot of the screen, in every mode but
//! command mode and the others whose screen has its own (BARE_MODES).

use crate::bindings::{bar_labels, Action, BindingLabel, NO_ACTION};
use crate::context::{Context, Mode};
use crate::gamepad::Button;
use isorun_webtiles::formatted_string_to_text;

const TOUCHED_BUTTONS: [Button; 10] = [Button::B, Button::LB, Button::LT, Button::X, Button::Y, Button::R3, Button::RT, Button::RB, Button::A, Button::Start];
const BARE_MODES: [Mode; 9] = [Mode::Command, Mode::Macro, Mode::Text, Mode::Yesno, Mode::Prompt, Mode::Lobby, Mode::Spectating, Mode::Newgame, Mode::Dialog];

/// Whether the bar has a button for `l`. R3 and Start are the pad's own elsewhere (examine, the
/// Isorun menu, which the screen's corners hold on touch), but in a menu R3 selects all and Start
/// is the menu's Enter: a menu of marks takes what is marked only with it (menu.cc
/// CMD_MENU_ACCEPT_SELECTION), and a phone has no Enter, so without them a pickup could not be
/// finished. The shop's Start comes only where it is the situation's (buy), not its plain
/// describe, which A does already.
fn touched(l: &BindingLabel, ctx: &Context) -> bool {
    match l.button {
        Button::R3 => ctx.mode == Mode::Menu,
        Button::Start => ctx.mode == Mode::Menu && (l.contextual || ctx.menu.as_ref().is_some_and(|m| m.shop.is_none())),
        b => TOUCHED_BUTTONS.contains(&b),
    }
}

/// The bar's buttons: the bindings of the touched buttons that do something here, each label
/// once, A last (at the right, under the thumb) but for a menu's accept after it, B first.
pub fn touch_labels(ctx: &Context) -> Vec<BindingLabel> {
    let order = |b: Button| TOUCHED_BUTTONS.iter().position(|x| *x == b).unwrap_or(usize::MAX);
    let mut labels: Vec<BindingLabel> =
        bar_labels(ctx).into_iter().filter(|l| touched(l, ctx) && !l.teaching && !l.label.is_empty() && l.label != NO_ACTION).collect();
    // sorted from A back to B, so the first of a label kept is the one nearest A
    labels.sort_by(|a, b| order(b.button).cmp(&order(a.button)));
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for l in labels {
        if seen.contains(&l.label) {
            continue;
        }
        seen.push(l.label.clone());
        out.push(l);
    }
    out.reverse();
    out
}

/// The bar's prominent (gold) button: the one that finishes what the screen is for. A, but in a
/// menu of marks the accept (Start, Enter) once something is marked, since A there only marks a row.
pub fn prominent(labels: &[BindingLabel]) -> Option<Button> {
    if labels.iter().any(|l| l.button == Button::Start && l.contextual) {
        Some(Button::Start)
    } else {
        labels.iter().any(|l| l.button == Button::A).then_some(Button::A)
    }
}

/// The labels the bar shows now: none where it is hidden.
pub fn shown_labels(ctx: &Context, shown: bool) -> Vec<BindingLabel> {
    if shown && !BARE_MODES.contains(&ctx.mode) {
        touch_labels(ctx)
    } else {
        Vec::new()
    }
}

const INK: egui::Color32 = egui::Color32::from_rgb(0xe9, 0xe2, 0xd0);

/// The bar, drawn along the foot of `screen` (the safe area's rectangle): returns the action of
/// the button tapped this frame, and the bar's rectangle (None when it is hidden).
pub fn touch_bar(ui: &mut egui::Ui, ctx: &Context, shown: bool, screen: egui::Rect) -> (Option<Action>, Option<egui::Rect>) {
    let labels = shown_labels(ctx, shown);
    if labels.is_empty() {
        return (None, None);
    }
    let gold = prominent(&labels);
    let caps = crate::cell_menu::caps_family(ui.ctx());
    let font = egui::FontId::new(13.0, caps);
    let (gap, pad, h) = (6.0, 8.0, 42.0);
    // the buttons' widths: the label plus 14px each side, at most 14em
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| {
            let text = formatted_string_to_text(&l.label);
            let w = ui.fonts_mut(|f| f.layout_no_wrap(text, font.clone(), INK).size().x);
            (w + 28.0).min(14.0 * 13.0)
        })
        .collect();
    // flex-wrap: wrap-reverse, centred: rows fill from the bottom up
    let avail = screen.width() - 2.0 * pad;
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut row_w = 0.0;
    for (i, w) in widths.iter().enumerate() {
        let need = if rows.last().unwrap().is_empty() { *w } else { row_w + gap + w };
        if need > avail && !rows.last().unwrap().is_empty() {
            rows.push(vec![i]);
            row_w = *w;
        } else {
            rows.last_mut().unwrap().push(i);
            row_w = need;
        }
    }
    let bar_h = rows.len() as f32 * h + (rows.len() as f32 - 1.0) * gap + 2.0 * pad;
    let bar = egui::Rect::from_min_max(egui::pos2(screen.left(), screen.bottom() - bar_h), screen.max);
    let painter = ui.painter().clone().with_layer_id(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("isorun-touch-bar")));
    // the Crypt look (isorun_ui::crypt): a dark strip under an iron edge on an outline
    let px = isorun_ui::crypt::art_px(ui.ctx(), 1.0) * 0.5;
    painter.rect_filled(bar, 0.0, egui::Color32::from_rgba_unmultiplied(8, 9, 10, 245));
    painter.rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2(bar.width(), px)), 0.0, isorun_ui::crypt::colour::OUTLINE);
    painter.rect_filled(egui::Rect::from_min_size(bar.min + egui::vec2(0.0, px), egui::vec2(bar.width(), px)), 0.0, isorun_ui::crypt::colour::IRON_EDGE);
    let mut tapped = None;
    // the bar is a layer of its own over the dock: its buttons take the taps, and the rest of
    // the bar keeps them from the dock's buttons under it (a tap on one of the bar's went to the
    // quick slot under it)
    let ectx = ui.ctx().clone();
    egui::Area::new(egui::Id::unique("isorun-touch-bar-area")).order(egui::Order::Foreground).fixed_pos(bar.min).show(&ectx, |ui| {
        // allocated, not only interacted: the area is as large as the bar, so the layer under a
        // finger on the bar is the bar's (`layer_id_at`), and the game does not take the tap for one
        // outside crawl's menu (Back: Escape, the menu gone before the button's Enter came)
        ui.allocate_rect(bar, egui::Sense::click());
        for (r, row) in rows.iter().enumerate() {
            // wrap-reverse: the first row is the bottom one
            let y = bar.bottom() - pad - h - r as f32 * (h + gap);
            let total: f32 = row.iter().map(|&i| widths[i]).sum::<f32>() + gap * (row.len() as f32 - 1.0);
            let mut x = bar.center().x - total / 2.0;
            for &i in row {
                let l = &labels[i];
                let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(widths[i], h));
                x += widths[i] + gap;
                let resp = ui.interact(rect, egui::Id::unique(("isorun-touch-button", l.button)), egui::Sense::click());
                // a stone button; the one the pad's A takes is oxblood, Back is quiet
                let look = match l.button {
                    b if Some(b) == gold => isorun_ui::crypt::Button::Primary,
                    Button::B => isorun_ui::crypt::Button::Quiet,
                    _ if resp.is_pointer_button_down_on() => isorun_ui::crypt::Button::Selected,
                    _ => isorun_ui::crypt::Button::Normal,
                };
                isorun_ui::crypt::button(&painter, rect, look, px, ui.input(|i| i.time));
                let text = formatted_string_to_text(&l.label);
                let ink = look.text();
                let galley = painter.layout(text, font.clone(), ink, (widths[i] - 28.0).max(1.0));
                isorun_ui::crypt::shadowed(&painter, rect.center() - galley.size() / 2.0, galley, ink, px);
                if resp.clicked() {
                    tapped = Some(l.action.clone());
                }
            }
        }
    });
    (tapped, Some(bar))
}
