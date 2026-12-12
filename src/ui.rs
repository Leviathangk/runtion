//! Notra UI's popup anatomy for the pickers Notra has no component for: a select's choices with
//! a search, a filter's editor, a column's menu with its name to change. They open from a
//! trigger like Notra's dropdown menu, on its card, with its rows.

use crate::settings::IconStyle;
use notra_ui::{Placement, Theme, black, shadow};
use rune::{El, Icon, col, el, icon, row, spacer, text};

/// Use the same artwork inside Notra controls and the Rune window chrome
/// as in the menus and document. Other icon sources keep their own identity.
pub(crate) fn styled_icon(original: &Icon, style: IconStyle) -> Option<&'static Icon> {
    let name = match original.name {
        "kit-sidebar" => "sidebar",
        "kit-inspector" => "sidebar-right",
        "notra-smile" => "emoji-smile",
        "notra-chevrons-up-down" => "chevron-up-down",
        "notra-kbd-arrow-up" => "arrow-up",
        "notra-kbd-arrow-down" => "arrow-down",
        name => name
            .strip_prefix("notra-")
            .or_else(|| name.strip_prefix("lunicons-two-tone-"))?,
    };
    crate::icons::named(name, style)
}

// Separate callbacks make Rune rebuild memoized controls on a style change.
fn component_icon(original: &Icon) -> Option<&'static Icon> {
    styled_icon(original, IconStyle::TwoTone)
}

pub(crate) fn use_icon_style(style: IconStyle) {
    rune::text::set_icon_swap(Some(match style {
        IconStyle::TwoTone => component_icon,
        IconStyle::Outline => |original| styled_icon(original, IconStyle::Outline),
        IconStyle::Solid => |original| styled_icon(original, IconStyle::Solid),
    }));
}

pub(crate) fn install_icons() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| use_icon_style(IconStyle::default()));
}

/// Rune can reuse a previous frame's draw commands for unchanged controls.
/// Include the style in inherited paint state for the window and its overlays
/// so changing artwork also refreshes those controls, preserving focus and scroll.
pub(crate) fn window(style: IconStyle, base: El, overlays: Vec<El>) -> El {
    let mark = match style {
        IconStyle::TwoTone => 0,
        IconStyle::Outline => 1,
        IconStyle::Solid => 2,
    };
    rune_kit::root(base, overlays).mark(mark)
}

const ROW_HEIGHT: f32 = 30.0;
const ROW_RADIUS: f32 = 10.0;
const CARD_RADIUS: f32 = 14.0;

/// Notra's popup card around `content`.
pub fn card(t: &Theme, content: El) -> El {
    let c = &t.c;
    let e = t
        .corner(
            content.fill(c.panel).border(1.0, c.panel_border),
            CARD_RADIUS,
        )
        .box_shadow(shadow(0.0, 0.0, 2.0, c.shell))
        .box_shadow(shadow(0.0, 0.0, 3.0, c.shell_border));
    if t.dark {
        e.box_shadow(shadow(2.0, 4.0, 0.0, black(0.3)))
            .box_shadow(shadow(16.0, 32.0, -8.0, black(0.6)))
    } else {
        e.box_shadow(shadow(1.0, 2.0, 0.0, black(0.05)))
            .box_shadow(shadow(12.0, 32.0, -8.0, black(0.16)))
    }
}

/// The column a card's rows sit in.
pub fn list() -> El {
    col().w_full().items_stretch().padding(6.0).gap(2.0)
}

/// A row that can be chosen: its icon or mark, its label, and a check when it's the one.
pub fn item(
    t: &Theme,
    key: impl Into<String>,
    label: impl Into<String>,
    lead: Option<El>,
    on: Option<bool>,
) -> El {
    let label = label.into();
    let mut e = t
        .corner(
            row()
                .key(key.into())
                .w_full()
                .h(ROW_HEIGHT)
                .pl(10.0)
                .pr(10.0)
                .gap(8.0)
                .center_y(),
            ROW_RADIUS,
        )
        .hover_group()
        .cursor(rune::Cursor::Pointer)
        .role("menuitem")
        .label(label.clone())
        .focus_highlight(t.c.shell)
        .no_focus_ring();
    if let Some(l) = lead {
        e = e.child(
            row()
                .key("lead")
                .w(16.0)
                .shrink_by(0.0)
                .center()
                .child(l)
                .a11y_hidden(),
        );
    }
    e = e
        .child(
            text(label)
                .font(t.ty.sm)
                .color(t.c.popover_foreground)
                .truncate(),
        )
        .child(spacer());
    if let Some(on) = on {
        e = e.checked(on).child(
            icon(&crate::icons::CHECK, 16.0)
                .color(t.c.foreground)
                .opacity(if on { 1.0 } else { 0.0 }),
        );
    }
    e
}

/// A row that destroys something: its icon and label in the destructive colour.
pub fn danger_item(t: &Theme, key: impl Into<String>, label: &str, g: &'static Icon) -> El {
    t.corner(
        row()
            .key(key.into())
            .w_full()
            .h(ROW_HEIGHT)
            .pl(10.0)
            .pr(10.0)
            .gap(8.0)
            .center_y(),
        ROW_RADIUS,
    )
    .cursor(rune::Cursor::Pointer)
    .role("menuitem")
    .label(label.to_owned())
    .focus_highlight(t.c.destructive.alpha(0.1))
    .no_focus_ring()
    .child(icon(g, 16.0).color(t.c.destructive))
    .child(text(label.to_owned()).font(t.ty.sm).color(t.c.destructive))
}

/// A row's 16-point icon, muted.
pub fn glyph(t: &Theme, g: &'static Icon) -> El {
    icon(g, 16.0)
        .color(t.c.muted_foreground)
        .group_color(t.c.foreground)
}

/// A hairline between groups of rows.
pub fn separator(t: &Theme) -> El {
    el().h(1.0).mx(6.0).my(3.0).fill(t.c.row_border)
}

/// Keep long menus scrollable inside the window. Notra mounts the popup
/// last, after its dismiss layer. Apply the limit only to that surface.
pub fn dropdown(menu: notra_ui::DropdownMenu, look: &crate::view::Look, layer: &mut Vec<El>) -> El {
    let count = layer.len();
    let trigger = menu.build(&look.t, layer);
    if layer.len() > count
        && let Some(popup) = layer.pop()
    {
        let room = (look.window_height - if look.scale > 1.2 { 90.0 } else { 68.0 }).max(140.0);
        layer.push(popup.max_h(room).scroll(rune::ScrollSpec {
            stick_bottom: false,
        }));
    }
    trigger
}

/// Notra's dropdown menu opened at a window point, as a right-click opens a context menu.
pub fn context(
    t: &Theme,
    menu: notra_ui::DropdownMenu,
    at: rune::PointerPress,
    layer: &mut Vec<El>,
) {
    let anchor = menu
        .trigger(el().size(1.0, 1.0))
        .open(true)
        .build(t, layer)
        .pin(Some(at.x), Some(at.y), None, None);
    layer.push(anchor);
}

/// A card that opens from a trigger while `open`: under it unless placed otherwise. A press
/// outside or Escape calls the close handler.
pub struct Pop {
    key: String,
    open: bool,
    placement: Placement,
}

impl Pop {
    pub fn new(key: impl Into<String>, open: bool) -> Pop {
        Pop {
            key: key.into(),
            open,
            placement: Placement::BottomStart,
        }
    }

    pub fn placement(mut self, placement: Placement) -> Pop {
        self.placement = placement;
        self
    }

    /// Keep the keyed trigger stable. A closed cell picker should never
    /// construct an editor and copy every option in its column.
    pub fn build<S: 'static>(
        self,
        t: &Theme,
        trigger: El,
        content: impl FnOnce() -> El,
        close: impl Fn(&mut S) + 'static,
        layer: &mut Vec<El>,
    ) -> El {
        let popup = rune_headless::Popover::new(self.key)
            .open(self.open)
            .placement(self.placement)
            .gap(6.0)
            .trigger(trigger);
        if !self.open {
            return popup.build(layer);
        }
        popup
            .content(card(
                t,
                content().max_h(340.0).scroll(rune::ScrollSpec {
                    stick_bottom: false,
                }),
            ))
            .on_close(close)
            .build(layer)
    }
}

/// A dialog with no automatic header or padding. Its content owns the edge
/// insets, so a search bar or sidebar can meet the frame on all sides.
pub fn panel(
    key: &str,
    title: &str,
    body: El,
    look: &crate::view::Look,
    close: impl Fn(&mut crate::App) + 'static,
    layer: &mut Vec<El>,
) {
    let c = &look.t.c;
    let surface = col()
        .radius(16.0)
        .continuous_corners()
        .fill(c.panel)
        .border(1.0, c.panel_border)
        .box_shadow(shadow(
            14.0,
            46.0,
            -8.0,
            black(if look.dark { 0.45 } else { 0.20 }),
        ))
        .child(rune_headless::Dialog::focus_shield())
        .child(body);
    rune_headless::Dialog::new(key)
        .open(true)
        .label(title)
        .scrim(el().fill(c.scrim).backdrop_blur(2.0))
        .content(surface)
        .on_close(close)
        .build(layer);
}
