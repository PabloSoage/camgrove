//! How the window looks: its colours, its letters, and the few pieces that egui does not have.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, FontData, FontFamily, FontId, Frame, Layout, Margin, Rect,
    Response, RichText, Role, Sense, Shadow, Stroke, StrokeKind, TextStyle, Theme, Ui, Vec2, Visuals, WidgetInfo, pos2,
    vec2,
};
pub use egui_phosphor::regular as icon;

/// The colours, of the dark window or of the light one.
pub struct Look {
    /// Behind everything.
    pub back: Color32,
    /// The bar at the side.
    pub side: Color32,
    /// What is over the back: cards, menus.
    pub card: Color32,
    /// Where one can write or press.
    pub field: Color32,
    /// The same, with the pointer over it.
    pub over: Color32,
    pub line: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    /// Behind what is chosen.
    pub soft: Color32,
    pub on_accent: Color32,
    pub red: Color32,
    pub soft_red: Color32,
}

const fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

const DARK: Look = Look {
    back: rgb(0x101413),
    side: rgb(0x0b0e0d),
    card: rgb(0x181d1b),
    field: rgb(0x212725),
    over: rgb(0x2b3330),
    line: rgb(0x272e2b),
    text: rgb(0xe9eeec),
    weak: rgb(0x93a09b),
    accent: rgb(0x56b98f),
    soft: rgb(0x1b3a2f),
    on_accent: rgb(0x07130e),
    red: rgb(0xe5584c),
    soft_red: rgb(0x3a1c1a),
};

const LIGHT: Look = Look {
    back: rgb(0xf5f7f6),
    side: rgb(0xffffff),
    card: rgb(0xffffff),
    field: rgb(0xeff3f1),
    over: rgb(0xe3e9e6),
    line: rgb(0xe1e7e4),
    text: rgb(0x14201b),
    weak: rgb(0x5f6e68),
    accent: rgb(0x1f7a58),
    soft: rgb(0xdcefe6),
    on_accent: rgb(0xffffff),
    red: rgb(0xc0372c),
    soft_red: rgb(0xfbe6e4),
};

pub fn look(ui: &Ui) -> &'static Look {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

/// The drawing and the colour of what was seen: the same ones in every app.
pub fn kind(kind: &str, weak: Color32) -> (&'static str, Color32) {
    match kind {
        "people" => (icon::PERSON, rgb(0x2f86de)),
        "face" => (icon::SMILEY, rgb(0x2f86de)),
        "dog_cat" => (icon::PAW_PRINT, rgb(0xd9822b)),
        "vehicle" => (icon::CAR, rgb(0x8f63e0)),
        "visitor" => (icon::BELL, rgb(0xc94f7c)),
        "package" => (icon::PACKAGE, rgb(0xa9743a)),
        "cry" => (icon::BABY, rgb(0xc94f7c)),
        "other" => (icon::WARNING_CIRCLE, weak),
        _ => (icon::PERSON_SIMPLE_RUN, weak),
    }
}

fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn visuals(dark: bool) -> Visuals {
    let look = if dark { &DARK } else { &LIGHT };
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = look.back;
    v.window_fill = look.card;
    v.window_stroke = Stroke::new(1.0, look.line);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(12);
    let shadow =
        Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 40 }) };
    (v.window_shadow, v.popup_shadow) = (shadow, shadow);
    v.extreme_bg_color = look.field;
    v.faint_bg_color = look.field;
    v.weak_text_color = Some(look.weak);
    v.hyperlink_color = look.accent;
    v.error_fg_color = look.red;
    v.selection.bg_fill = look.soft;
    v.selection.stroke = Stroke::new(1.0, look.accent);
    v.slider_trailing_fill = true;
    v.collapsing_header_frame = false;
    for (w, fill) in [
        (&mut v.widgets.noninteractive, look.card),
        (&mut v.widgets.inactive, look.field),
        (&mut v.widgets.hovered, look.over),
        (&mut v.widgets.active, look.over),
        (&mut v.widgets.open, look.over),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.0, look.text);
        w.corner_radius = CornerRadius::same(8);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, look.line);
    v
}

/// Dresses the whole window.
pub fn put(window: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let inter: [(&str, &'static [u8]); 2] = [
        ("inter", include_bytes!("../../../assets/fonts/Inter-Regular.ttf")),
        ("inter-bold", include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf")),
    ];
    // Those of egui stay after ours, for the letters that ours do not have.
    let rest = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for ((name, bytes), family) in inter.into_iter().zip([FontFamily::Proportional, bold()]) {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        fonts.families.insert(family, std::iter::once(name.to_owned()).chain(rest.iter().cloned()).collect());
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    if let Some(all) = fonts.families.get_mut(&bold()) {
        all.insert(1, "phosphor".into());
    }
    window.set_fonts(fonts);

    let mut style = egui::Style::default();
    let s = &mut style.spacing;
    s.item_spacing = vec2(8.0, 8.0);
    s.button_padding = vec2(12.0, 7.0);
    s.interact_size = vec2(36.0, 32.0);
    s.menu_margin = Margin::same(10);
    s.window_margin = Margin::same(18);
    s.slider_width = 180.0;
    s.slider_rail_height = 4.0;
    s.combo_width = 180.0;
    s.combo_height = 340.0;
    s.scroll = egui::style::ScrollStyle::floating();
    for (kind, size) in [(TextStyle::Body, 14.0), (TextStyle::Button, 14.0), (TextStyle::Small, 12.0)] {
        style.text_styles.insert(kind, FontId::proportional(size));
    }
    style.text_styles.insert(TextStyle::Heading, FontId::new(16.0, bold()));
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        window.set_style_of(theme, egui::Style { visuals: visuals(dark), ..style.clone() });
    }
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(bold())
}

/// The words small and grey under something.
pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(look(ui).weak));
}

/// A place for things that go together.
pub fn card<R>(ui: &mut Ui, inside: impl FnOnce(&mut Ui) -> R) -> R {
    let look = look(ui);
    let frame = Frame::new().fill(look.card).stroke(Stroke::new(1.0, look.line)).corner_radius(14).inner_margin(18);
    let all = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        inside(ui)
    });
    ui.add_space(8.0);
    all.inner
}

/// A column in the middle, that is not wider than what is easy to read.
pub fn column(ui: &mut Ui, wide: f32, inside: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let wide = wide.min(ui.available_width());
        let side = (ui.available_width() - wide) / 2.0;
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(wide);
                ui.add_space(4.0);
                inside(ui);
                ui.add_space(24.0);
            });
        });
    });
}

/// What it is at the left, and what changes it at the right.
pub fn row<R>(ui: &mut Ui, title: &str, detail: &str, right: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(ui.available_width(), if detail.is_empty() { 34.0 } else { 46.0 });
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_size(size);
        let done = right(ui);
        ui.add_space(8.0);
        let mut job = egui::text::LayoutJob::default();
        let (look, font) = (look(ui), FontId::proportional(14.0));
        job.append(title, 0.0, egui::TextFormat::simple(font, look.text));
        if !detail.is_empty() {
            job.append(&format!("\n{detail}"), 0.0, egui::TextFormat::simple(FontId::proportional(12.0), look.weak));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(job).wrap()));
        done
    })
    .inner
}

/// The switch of phones.
pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    if r.clicked() {
        *on ^= true;
        r.mark_changed();
    }
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, *on, name));
    if ui.is_rect_visible(rect) {
        let (look, how) = (look(ui), ui.ctx().animate_bool_responsive(r.id, *on));
        let off = if r.hovered() { look.over } else { look.field };
        let back = off.lerp_to_gamma(look.accent, how);
        let line = look.weak.gamma_multiply(0.45 * (1.0 - how));
        ui.painter().rect(rect, 11.0, back, Stroke::new(1.0, line), StrokeKind::Inside);
        let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, how);
        let ball = look.weak.lerp_to_gamma(look.on_accent, how);
        ui.painter().circle_filled(pos2(x, rect.center().y), 7.5, ball);
        if r.has_focus() {
            ui.painter().rect_stroke(rect.expand(3.0), 14.0, Stroke::new(1.5, look.accent), StrokeKind::Outside);
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A line with a switch. Gives whether it changed.
pub fn switch(ui: &mut Ui, on: &mut bool, title: &str, detail: &str) -> bool {
    row(ui, title, detail, |ui| toggle(ui, on, title).changed())
}

/// The button of what a page is for.
pub fn primary(ui: &Ui, text: &str) -> Button<'static> {
    let look = look(ui);
    Button::new(strong(text).color(look.on_accent)).fill(look.accent)
}

/// The button of what makes noise or cannot be undone.
pub fn danger(ui: &Ui, text: &str, loud: bool) -> Button<'static> {
    let look = look(ui);
    let (fill, color) = if loud { (rgb(0xc0372c), Color32::WHITE) } else { (look.soft_red, look.red) };
    Button::new(strong(text).color(color)).fill(fill)
}

/// A small button that is only a drawing. Its name is said by the pointer, and to whoever does not see it.
pub fn small(ui: &mut Ui, drawing: &str, name: &str) -> Response {
    let r =
        ui.add(Button::new(RichText::new(drawing).size(17.0)).frame_when_inactive(false).min_size(Vec2::splat(32.0)));
    named(ui, r, name)
}

fn named(ui: &Ui, r: Response, name: &str) -> Response {
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    r.on_hover_text(name)
}

/// A button of the bar under a video: a drawing over its name.
pub fn tool(ui: &mut Ui, drawing: &str, name: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(84.0, 62.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, name));
    if ui.is_rect_visible(rect) {
        let look = look(ui);
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&r));
        let fill = if on { look.soft } else { look.over };
        if on || open || r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 10.0, fill);
        }
        let color = if on { look.accent } else { look.text };
        let top = pos2(rect.center().x, rect.top() + 18.0);
        ui.painter().text(top, Align2::CENTER_CENTER, drawing, FontId::proportional(21.0), color);
        let font = FontId::proportional(11.5);
        let mut job = egui::text::LayoutJob::simple(name.to_owned(), font, if on { color } else { look.weak }, 80.0);
        (job.halign, job.wrap.max_rows) = (Align::Center, 2);
        let words = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.center().x, rect.top() + 32.0), words, color);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A line of the bar at the side. With `state`, a point that says if it is connected.
pub fn place(ui: &mut Ui, drawing: &str, name: &str, here: bool, state: Option<bool>) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, here, name));
    if ui.is_rect_visible(rect) {
        let look = look(ui);
        if here || r.hovered() || r.has_focus() {
            ui.painter().rect_filled(rect, 9.0, if here { look.soft } else { look.field });
        }
        let color = if here { look.accent } else { look.weak };
        let middle = rect.center().y;
        ui.painter().text(
            pos2(rect.left() + 20.0, middle),
            Align2::CENTER_CENTER,
            drawing,
            FontId::proportional(18.0),
            color,
        );
        let text = if state == Some(false) { look.weak } else { look.text };
        let font = FontId::new(14.0, if here { bold() } else { FontFamily::Proportional });
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 38.0 - 24.0);
        let words = ui.painter().layout_job(job);
        ui.painter().galley(pos2(rect.left() + 38.0, middle - words.size().y / 2.0), words, text);
        if let Some(on) = state {
            let color = if on { look.accent } else { look.red };
            ui.painter().circle_filled(pos2(rect.right() - 14.0, middle), 3.5, color);
        }
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// One of a few, side by side.
pub fn tabs<T: PartialEq + Clone>(ui: &mut Ui, now: &T, all: &[(T, String)]) -> Option<T> {
    let look = look(ui);
    let mut chosen = None;
    Frame::new().fill(look.field).corner_radius(10).inner_margin(3).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(2.0);
        ui.horizontal(|ui| {
            // Always read from the left, also in what is put from the right.
            let back = ui.layout().prefer_right_to_left();
            for i in 0..all.len() {
                let (one, name) = &all[if back { all.len() - 1 - i } else { i }];
                let on = one == now;
                let text = if on { strong(name).color(look.text) } else { RichText::new(name).color(look.weak) };
                let button = Button::selectable(on, text).fill(if on { look.card } else { Color32::TRANSPARENT });
                if ui.add(button.corner_radius(8).min_size(vec2(0.0, 28.0))).clicked() && !on {
                    chosen = Some(one.clone());
                }
            }
        });
    });
    chosen
}

/// Hides the corners of what is painted as a square, as videos are.
pub fn round(ui: &Ui, rect: Rect, radius: u8, behind: Color32) {
    ui.painter().rect_stroke(rect, radius, Stroke::new(f32::from(radius) * 0.5, behind), StrokeKind::Outside);
}

/// A number, with what it is worth at its side.
pub fn slider(ui: &mut Ui, value: &mut i32, range: std::ops::RangeInclusive<i32>) -> Response {
    // From right to left: the number goes first, always as wide.
    let words = RichText::new(value.to_string()).color(look(ui).weak);
    ui.add_sized([36.0, 20.0], egui::Label::new(words));
    let (from, to) = (*range.start() as f32, *range.end() as f32);
    let r = ui.add(egui::Slider::new(value, range).show_value(false));
    rail(ui, &r, (*value as f32 - from) / (to - from).max(1.0), look(ui).card);
    r
}

/// Paints a slider over the one of egui: a thin line with a ball.
pub fn rail(ui: &Ui, r: &Response, part: f32, behind: Color32) {
    let (look, middle) = (look(ui), r.rect.center().y);
    ui.painter().rect_filled(r.rect.expand(2.0), 0.0, behind);
    let radius = if r.hovered() || r.dragged() || r.has_focus() { 8.0 } else { 6.5 };
    // As egui counts it: the ball of its slider goes from side to side.
    let ends = r.rect.x_range().shrink(r.rect.height() / 2.5);
    let x = egui::lerp(ends.min..=ends.max, part.clamp(0.0, 1.0));
    let line = |from, to| Rect::from_x_y_ranges(from..=to, middle - 2.0..=middle + 2.0);
    ui.painter().rect_filled(line(r.rect.left(), r.rect.right()), 2.0, look.over);
    ui.painter().rect_filled(line(r.rect.left(), x), 2.0, look.accent);
    ui.painter().circle_filled(pos2(x, middle), radius, look.accent);
}
