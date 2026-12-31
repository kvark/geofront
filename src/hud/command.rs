//! NERV Command: a read-only summary of recorded missions, shown in the
//! city views. Painted only, so it never takes input.

use super::draw::*;
use crate::base::Base;
use crate::render::ViewMode;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Vec2};

const WIDTH: f32 = 540.0;
const PAD: f32 = 14.0;
const HEADER: f32 = 36.0;
const CARD_H: f32 = 76.0;
const GAP: f32 = 8.0;
const TEXT: Color32 = Color32::from_rgb(255, 208, 150);

pub(crate) fn show(ctx: &egui::Context, view: ViewMode, base: &Base) {
    if !matches!(view, ViewMode::CitySurface | ViewMode::CityUnderground) {
        return;
    }
    let screen = ctx.content_rect();
    // The existing side panel, including camera help, occupies the right side.
    let area = Rect::from_min_max(
        screen.min,
        Pos2::new(screen.max.x - super::HUD_WIDTH, screen.max.y),
    );
    if area.width() < 120.0 || area.height() < 120.0 {
        return;
    }
    let rows = base.pilots.len().div_ceil(2);
    let height = if base.last_result.is_some() {
        178.0 + rows as f32 * (CARD_H + GAP) + 6.0
    } else {
        164.0
    };
    let margin = 16.0;
    let s = (area.height() / 720.0)
        .clamp(0.8, 1.25)
        .min((area.width() - 2.0 * margin) / WIDTH)
        .min((area.height() - 2.0 * margin) / height);
    let size = Vec2::new(WIDTH * s, height * s);
    let outer = Rect::from_min_size(
        Pos2::new(area.min.x + margin, area.max.y - margin - size.y),
        size,
    );
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("nerv-command"),
        ))
        .with_clip_rect(area);
    // Lay out every glyph before tessellating condensed text, as the MAGI HUD does.
    paint(&painter.with_clip_rect(Rect::NOTHING), outer, s, view, base);
    paint(&painter, outer, s, view, base);
}

fn paint(p: &Painter, outer: Rect, s: f32, view: ViewMode, base: &Base) {
    let at = |x: f32, y: f32| outer.min + Vec2::new(x, y) * s;
    let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at(x, y), Vec2::new(w, h) * s);
    let inner = WIDTH - 2.0 * PAD;

    frame(
        p,
        octagon(outer, 12.0 * s),
        Color32::from_rgb(8, 5, 2),
        st(1.3, AMBER),
    );
    condensed(
        p,
        at(PAD, 6.0),
        Align2::LEFT_TOP,
        "NERV COMMAND",
        20.0 * s,
        0.78,
        1,
        AMBER,
    );
    let location = if view == ViewMode::CityUnderground {
        "GEOFRONT // UNDERGROUND"
    } else {
        "TOKYO-3 // SURFACE"
    };
    mono(
        p,
        at(WIDTH - PAD, 13.0),
        Align2::RIGHT_TOP,
        location,
        10.0 * s,
        AMBER,
    );
    hazard(p, rect(PAD, HEADER - 2.0, 72.0, 4.0), AMBER);
    p.line_segment(
        [at(PAD + 78.0, HEADER), at(WIDTH - PAD, HEADER)],
        st(1.0, AMBER_DIM),
    );

    let half = inner / 2.0;
    mono(p, at(PAD, 44.0), Align2::LEFT_TOP, "FUNDS", 10.0 * s, AMBER);
    mono(
        p,
        at(PAD + half, 44.0),
        Align2::LEFT_TOP,
        "MISSIONS COMPLETED",
        10.0 * s,
        AMBER,
    );
    condensed(
        p,
        at(PAD, 56.0),
        Align2::LEFT_TOP,
        &base.funds.to_string(),
        27.0 * s,
        0.78,
        1,
        TEXT,
    );
    condensed(
        p,
        at(PAD + half, 56.0),
        Align2::LEFT_TOP,
        &base.missions_completed.to_string(),
        27.0 * s,
        0.78,
        1,
        TEXT,
    );

    let Some(last) = &base.last_result else {
        p.line_segment([at(PAD, 92.0), at(WIDTH - PAD, 92.0)], st(1.0, AMBER_DIM));
        let center = Pos2::new(outer.center().x, at(0.0, 118.0).y);
        condensed(
            p,
            center,
            Align2::CENTER_CENTER,
            "No operations on record",
            22.0 * s,
            0.82,
            1,
            AMBER,
        );
        p.text(
            Pos2::new(outer.center().x, at(0.0, 141.0).y),
            Align2::CENTER_CENTER,
            "Finish a mission to record its results here.",
            FontId::monospace(10.5 * s),
            TEXT,
        );
        return;
    };

    let city = (base.city_integrity / 100.0).clamp(0.0, 1.0);
    let city_color = if base.city_integrity > 60.0 {
        GREEN
    } else if base.city_integrity > 30.0 {
        AMBER
    } else {
        RED
    };
    mono(
        p,
        at(PAD, 99.0),
        Align2::LEFT_CENTER,
        "CITY INTEGRITY",
        10.5 * s,
        AMBER,
    );
    bar(
        p,
        rect(PAD + 112.0, 95.0, inner - 154.0, 8.0),
        city,
        city_color,
    );
    mono(
        p,
        at(WIDTH - PAD, 99.0),
        Align2::RIGHT_CENTER,
        &format!("{:.0}%", base.city_integrity),
        11.0 * s,
        TEXT,
    );

    let result_rect = rect(PAD, 114.0, inner, 32.0);
    frame(
        p,
        octagon(result_rect, 5.0 * s),
        if last.won {
            Color32::from_rgb(32, 19, 6)
        } else {
            Color32::from_rgb(48, 12, 8)
        },
        st(1.0, if last.won { AMBER_DIM } else { RED }),
    );
    let result = format!(
        "{}   RANK {}  ·  {} TURN{}  ·  CITY DAMAGE {:.0}%  ·  EVAS LOST {}",
        if last.won {
            "LAST RESULT"
        } else {
            "LAST RESULT · DEFEAT"
        },
        last.rank,
        last.turns,
        if last.turns == 1 { "" } else { "S" },
        last.city_damage,
        last.evas_lost,
    );
    fit(
        p,
        result_rect.left_center() + Vec2::new(10.0 * s, 0.0),
        &result,
        11.0 * s,
        inner * s - 20.0 * s,
        if last.won { TEXT } else { RED },
    );

    mono(
        p,
        at(PAD, 156.0),
        Align2::LEFT_TOP,
        "PILOT STATUS  //  END OF LAST MISSION",
        10.0 * s,
        AMBER,
    );
    let card_w = (inner - GAP) / 2.0;
    for (i, pilot) in base.pilots.iter().enumerate() {
        let x = PAD + (i % 2) as f32 * (card_w + GAP);
        let y = 174.0 + (i / 2) as f32 * (CARD_H + GAP);
        let card = rect(x, y, card_w, CARD_H);
        frame(
            p,
            octagon(card, 7.0 * s),
            Color32::from_rgb(22, 13, 5),
            st(1.0, AMBER_DIM),
        );
        condensed(
            p,
            at(x + 10.0, y + 5.0),
            Align2::LEFT_TOP,
            &pilot.name.to_uppercase(),
            16.0 * s,
            0.8,
            1,
            AMBER,
        );
        mono(
            p,
            at(x + card_w - 10.0, y + 10.0),
            Align2::RIGHT_TOP,
            &format!("LOYALTY {:.0}%", pilot.loyalty * 100.0),
            9.5 * s,
            TEXT,
        );
        for (row, (label, value, color)) in [
            ("SYNC", pilot.sync, CYAN),
            (
                "STRESS",
                pilot.stress,
                if pilot.stress >= 0.7 { RED } else { ORANGE },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let cy = y + 37.0 + row as f32 * 21.0;
            mono(
                p,
                at(x + 10.0, cy),
                Align2::LEFT_CENTER,
                label,
                10.0 * s,
                TEXT,
            );
            bar(
                p,
                rect(x + 58.0, cy - 3.5, card_w - 106.0, 7.0),
                value,
                color,
            );
            mono(
                p,
                at(x + card_w - 10.0, cy),
                Align2::RIGHT_CENTER,
                &format!("{:.0}%", value * 100.0),
                10.0 * s,
                TEXT,
            );
        }
    }
}

fn mono(p: &Painter, pos: Pos2, align: Align2, text: &str, size: f32, color: Color32) {
    p.text(pos, align, text, FontId::monospace(size), color);
}

fn fit(p: &Painter, pos: Pos2, text: &str, size: f32, max: f32, color: Color32) {
    let width = p
        .layout_no_wrap(text.to_owned(), FontId::monospace(size), color)
        .size()
        .x;
    let size = if width > max {
        size * max / width
    } else {
        size
    };
    mono(p, pos, Align2::LEFT_CENTER, text, size, color);
}

fn bar(p: &Painter, r: Rect, value: f32, color: Color32) {
    p.rect_filled(r, 0.0, Color32::from_rgb(48, 30, 14));
    let mut filled = r;
    filled.max.x = r.min.x + r.width() * value.clamp(0.0, 1.0);
    p.rect_filled(filled, 0.0, color);
    p.rect_stroke(
        r.expand(1.0),
        0.0,
        st(0.8, AMBER_DIM),
        egui::StrokeKind::Outside,
    );
}
