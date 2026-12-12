//! The first window and the smaller form used when adding another workspace.
use crate::view::Look;
use crate::{App, Connect, Sync, icons};
use notra_ui as nu;
use rune::{Cursor, El, Tx, col, el, icon, row, text};

/// Use the app's own mark. Decode it once, only on the signed-out screen.
fn mark(size: f32) -> El {
    static MARK: std::sync::LazyLock<rune::Pixels> = std::sync::LazyLock::new(|| {
        let image = rune::image::png_rgba8(include_bytes!("../packaging/icon.png"))
            .expect("bundled application icon");
        rune::Pixels::from_rgba(image.width(), image.height(), image.into_raw())
    });
    el().key("login-mark")
        .size(size, size)
        .pixels(&MARK)
        .a11y_hidden()
}

fn setup_help(look: &Look) -> El {
    let instructions = |message: &'static str| {
        text(message)
            .font(look.style(13., 19., 400.))
            .color(look.text())
            .wrap()
    };
    let portal = nu::Button::new("Open Notion connections")
        .variant(nu::ButtonVariant::Outline)
        .trailing_icon(&icons::EXTERNAL_LINK)
        .on_press_tx(|s: &mut App, tx: &mut Tx| {
            s.follow_link("https://app.notion.com/developers/connections", tx)
        })
        .build(&look.t)
        .key("connect-open");
    col()
        .key("connect-instructions")
        .w_full().padding(14.).gap(10.).fill(look.wash()).radius(12.)
        .child(instructions("Create an internal connection for your workspace, then copy its API token from Configuration."))
        .child(portal)
        .child(instructions("In Notion, open a page’s menu and choose Add connections. Select your connection to share that page with Produktive."))
}

fn form(c: &Connect, look: &Look) -> El {
    let field = nu::Input::new(&c.edit)
        .size(nu::InputSize::Lg)
        .placeholder("Paste your integration secret")
        .label("Integration secret")
        .secure(true)
        .invalid(c.error.is_some())
        .disabled(c.checking)
        .on_edit(App::connect_edit)
        .on_change(|s: &mut App, _: &mut Tx| {
            if let Some(c) = &mut s.connect {
                c.error = None;
            }
        })
        .on_submit(|s: &mut App, _: &mut Tx| s.submit_connect())
        .build(&look.t)
        .h(40.0_f32.max(30. * look.scale))
        .key("connect-token");
    let submit = nu::Button::new(if c.checking {
        "Connecting…"
    } else {
        "Connect to Notion"
    })
    .icon(if c.checking {
        &icons::LOADER
    } else {
        &icons::BRAND_NOTION
    })
    .size(nu::ButtonSize::Lg)
    .full_width()
    .disabled(c.checking)
    .on_press(|s: &mut App| s.submit_connect())
    .build(&look.t)
    .h(40.0_f32.max(30. * look.scale))
    .key("connect-submit");
    let help = row()
        .key("connect-help")
        .center_y()
        .gap(4.)
        .py(5.)
        .role("button")
        .label("How to get an integration secret")
        .expanded(c.help)
        .cursor(Cursor::Pointer)
        .child(
            text("How to get a secret")
                .font(look.style(13., 18., 500.))
                .color(look.text()),
        )
        .child(
            icon(
                if c.help {
                    &icons::CHEVRON_UP
                } else {
                    &icons::CHEVRON_DOWN
                },
                14.,
            )
            .color(look.muted())
            .a11y_hidden(),
        )
        .on_press(|s: &mut App, tx: &mut Tx| {
            if let Some(c) = &mut s.connect {
                c.help = !c.help;
                tx.scroll_into_view(if c.help {
                    "connect-instructions"
                } else {
                    "connect-token"
                });
            }
        });
    col()
        .key("connect-body")
        .w_full()
        .gap(if look.window_height < 580. && look.scale > 1.2 {
            7.
        } else {
            12.
        })
        .child(
            col()
                .key("connect-input-group")
                .w_full()
                .gap(7.)
                .child(
                    text("Integration secret")
                        .key("connect-label")
                        .font(look.style(13., 18., 550.))
                        .color(look.text()),
                )
                .child(field)
                .children(c.error.as_ref().map(|message| {
                    text(message.clone())
                        .key("connect-error")
                        .role("alert")
                        .font(look.style(13., 18., 400.))
                        .color(look.tint(crate::notion::Tint::Red))
                        .wrap()
                })),
        )
        .child(submit)
        .child(
            row().key("connect-storage").w_full().center().child(
                text(format!(
                    "Produktive saves your secret in {}.",
                    crate::secret::vault_name()
                ))
                .font(look.style(12., 17., 400.))
                .color(look.muted())
                .wrap(),
            ),
        )
        .children(
            (!c.checking).then(|| row().key("connect-help-row").w_full().center().child(help)),
        )
        .children((c.help && !c.checking).then(|| setup_help(look)))
}

pub fn screen(s: &App, look: &Look) -> El {
    let compact = look.window_height < 580.;
    let title = text("Welcome to Produktive")
        .key("login-title")
        .role("heading")
        .level(1)
        .font(if compact {
            look.style(23., 28., 620.)
        } else {
            look.style(26., 32., 620.)
        })
        .color(look.text());
    let header = if compact {
        row()
            .w_full()
            .center()
            .gap(9.)
            .child(mark(46.))
            .child(title)
    } else {
        col()
            .w_full()
            .center()
            .gap(7.)
            .child(mark(88.))
            .child(title)
            .child(
                text("Work locally or connect a Notion workspace.")
                    .font(look.style(14., 20., 400.))
                    .color(look.muted())
                    .wrap(),
            )
    };
    let mut body = col()
        .w((356. * look.scale).clamp(356., 480.))
        .items_stretch()
        .gap(if compact { 12. } else { 24. })
        .child(header);
    if let Some(c) = &s.connect {
        if !c.checking {
            let busy = s.opening_local.is_some();
            let local = nu::Button::new(if busy {
                "Opening workspace…"
            } else {
                "Use local workspace"
            })
            .variant(nu::ButtonVariant::Outline)
            .icon(&icons::DATABASE)
            .size(nu::ButtonSize::Lg)
            .full_width()
            .disabled(busy)
            .on_press(App::open_local)
            .build(&look.t)
            .h(40.0_f32.max(30. * look.scale))
            .key("login-local");
            let divider = || el().grow(1.).h(1.).fill(look.line());
            body = body.child(
                col()
                    .w_full()
                    .gap(if compact { 7. } else { 14. })
                    .child(local)
                    .child(
                        row()
                            .w_full()
                            .gap(12.)
                            .center_y()
                            .child(divider())
                            .child(
                                text("or")
                                    .font(look.style(12., 16., 400.))
                                    .color(look.muted()),
                            )
                            .child(divider()),
                    ),
            );
        }
        body = body.child(form(c, look));
        if c.checking {
            body = body.child(
                row().key("login-cancel").w_full().center().child(
                    nu::Button::new("Cancel")
                        .variant(nu::ButtonVariant::Ghost)
                        .on_press(App::cancel_connect)
                        .build(&look.t)
                        .key("connect-cancel"),
                ),
            );
        }
    }
    let viewport = (look.window_height - 44.).max(200.);
    col()
        .key("login")
        .w_full()
        .h_full()
        .fill(look.t.c.background)
        .child(row().h(44.).w_full().window_drag().key("login-titlebar"))
        .child(
            col()
                .key("login-scroll")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .w_full()
                        .min_h(viewport)
                        .pt(12.)
                        .pb(if compact { 24. } else { 56. })
                        .center()
                        .child(body),
                ),
        )
}

pub fn dialog(s: &App, look: &Look, layer: &mut Vec<El>) {
    let Some(c) = &s.connect else { return };
    let title = if s.needs_reconnect() {
        "Reconnect to Notion"
    } else {
        "Connect a workspace"
    };
    let cancel = nu::Button::icon_only(&icons::X, "Cancel")
        .variant(nu::ButtonVariant::Ghost)
        .on_press(App::cancel_connect)
        .build(&look.t)
        .key("connect-cancel");
    let header = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(
            text(title)
                .font(look.style(18., 24., 600.))
                .color(look.text())
                .grow(1.)
                .min_w(0.)
                .wrap(),
        )
        .child(cancel);
    let content = col()
        .w((432. * look.scale).clamp(432., 560.))
        .max_h(look.window_height - 64.)
        .child(header.pl(24.).pr(16.).pt(16.).pb(8.))
        .child(
            col()
                .key("connect-scroll")
                .w_full()
                .min_h(0.)
                .shrink()
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(form(c, look).px(24.).pt(12.).pb(16.)),
        );
    debug_assert_ne!(s.sync, Sync::SignedOut);
    crate::ui::panel("connect", title, content, look, App::cancel_connect, layer);
}
