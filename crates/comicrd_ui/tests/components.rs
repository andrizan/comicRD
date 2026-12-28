//! How the components behave under a pointer and a keyboard, in a headless
//! window. How they look is checked by eye in `examples/gallery.rs`.

use std::time::Duration;

use comicrd_ui::{
    AppIcon, BackToTopButton, Confirm, HoverCard, MenuItem, MenuState, Mode, PageHeading,
    PaletteExt as _, SearchField, SectionHeading, Segment, SoftButton, SoftChip, SoftIconButton,
    SoftMenu, SoftProgressBar, SoftSegmented, SoftSlider, SoftSortMenu, SoftSwitch, Style,
    TypeStyled as _, open_confirm, open_notice, palette, set_mode, set_style,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, MouseButton, Render, Role, SharedString,
    TestAppContext, Window, WindowHandle, base::Root, div, point, prelude::*, px, size,
};

/// What the components reported.
#[derive(Default)]
struct Log {
    presses: usize,
    text: Vec<SharedString>,
    numbers: Vec<f32>,
    flags: Vec<bool>,
}

type Build = Box<dyn Fn(&mut Host, &mut Window, &mut Context<Host>) -> AnyElement>;

/// A page holding whatever a test builds.
struct Host {
    log: Log,
    build: Option<Build>,
}

impl Host {
    /// A callback that writes what it is given to the log and draws again.
    fn logs<T: 'static>(
        cx: &Context<Self>,
        write: impl Fn(&mut Log, T) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let host = cx.entity().downgrade();
        move |value, _, cx| {
            _ = host.update(cx, |host, cx| {
                write(&mut host.log, value);
                cx.notify();
            });
        }
    }

    fn presses(cx: &Context<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        let log = Self::logs(cx, |log, ()| log.presses += 1);
        move |window, cx| log((), window, cx)
    }
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let build = self
            .build
            .take()
            .expect("a page is not rendered inside itself");
        let content = build(self, window, cx);
        self.build = Some(build);
        div().size_full().p(px(80.)).base_text().child(content)
    }
}

fn open<E: IntoElement>(
    cx: &mut TestAppContext,
    build: impl Fn(&mut Host, &mut Window, &mut Context<Host>) -> E + 'static,
) -> (WindowHandle<Root>, Entity<Host>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        comicrd_ui::init(cx);
        set_mode(Mode::Light, cx);
    });
    let mut host = None;
    let window = cx.open_window(size(px(900.), px(600.)), |window, cx| {
        let view = cx.new(|_| Host {
            log: Log::default(),
            build: Some(Box::new(move |host, window, cx| {
                build(host, window, cx).into_any_element()
            })),
        });
        host = Some(view.clone());
        Root::new(view, window, cx)
    });
    (window, host.expect("the window built its page"))
}

/// Runs a test step against the window of [`open`].
fn step<R>(
    cx: &mut TestAppContext,
    window: WindowHandle<Root>,
    step: impl FnOnce(&mut Window, &mut App) -> R,
) -> R {
    let result = cx
        .update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            step(window, cx)
        })
        .expect("the window is open");
    cx.run_until_parked();
    result
}

fn log<R>(cx: &mut TestAppContext, host: &Entity<Host>, read: impl FnOnce(&Log) -> R) -> R {
    cx.update(|cx| read(&host.read(cx).log))
}

#[gpui_kit::test]
fn a_button_is_pressed_by_pointer_enter_and_space(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |_, _, cx| {
        SoftButton::new("favorite", "Favorite")
            .icon(AppIcon::Star)
            .toggled(true)
            .on_press(Host::presses(cx))
    });
    step(cx, window, |window, cx| {
        let button = window.find("favorite");
        assert_eq!(button.role(), Some(Role::Button));
        assert_eq!(button.label(), Some("Favorite"));
        assert_eq!(button.checked(), Some(true));
        window.click("favorite", cx);
        assert_eq!(window.find("favorite").focused(), Some(true));
        window.press("enter", cx);
        window.press("space", cx);
    });
    assert_eq!(log(cx, &host, |log| log.presses), 3);
}

#[gpui_kit::test]
fn tab_reaches_a_button(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |_, _, cx| {
        div()
            .child(SoftButton::new("off", "Off").disabled(true))
            .child(SoftButton::new("on", "On").on_press(Host::presses(cx)))
    });
    step(cx, window, |window, cx| {
        window.press("tab", cx);
        assert_eq!(window.find("on").focused(), Some(true));
        window.press("enter", cx);
    });
    assert_eq!(log(cx, &host, |log| log.presses), 1);
}

#[gpui_kit::test]
fn a_disabled_button_ignores_presses(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |_, _, cx| {
        SoftButton::new("off", "Off")
            .disabled(true)
            .on_press(Host::presses(cx))
    });
    step(cx, window, |window, cx| {
        assert_eq!(window.find("off").disabled(), Some(true));
        window.click("off", cx);
        window.press("enter", cx);
    });
    assert_eq!(log(cx, &host, |log| log.presses), 0);
}

#[gpui_kit::test]
fn buttons_have_the_heights_of_the_design(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        div()
            .child(SoftButton::new("primary", "Label").primary())
            .child(SoftButton::new("soft", "Label").soft())
            .child(SoftButton::new("outline", "Label"))
            .child(SoftButton::new("text", "Label").text())
            .child(SoftButton::new("large", "Label").large())
            .child(SoftButton::new("pill", "Label").height(px(56.)).pill())
            .child(SoftButton::new("wide", "Label").expand())
    });
    step(cx, window, |window, _| {
        for (id, height) in [
            ("primary", 44.),
            ("soft", 44.),
            ("outline", 44.),
            ("text", 44.),
            ("large", 52.),
            ("pill", 56.),
        ] {
            assert_eq!(window.find(id).bounds().size.height, px(height), "{id}");
        }
        assert_eq!(window.find("wide").bounds().size.width, px(740.));
    });
}

#[gpui_kit::test]
fn an_icon_button_is_named_by_its_tooltip(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |_, _, cx| {
        SoftIconButton::new("star", AppIcon::Star, "Remove Favorite")
            .round()
            .toggled(true)
            .on_press(Host::presses(cx))
    });
    step(cx, window, |window, cx| {
        let button = window.find("star");
        assert_eq!(button.label(), Some("Remove Favorite"));
        assert_eq!(button.checked(), Some(true));
        assert_eq!(button.bounds().size, size(px(44.), px(44.)));
        window.click("star", cx);
    });
    assert_eq!(log(cx, &host, |log| log.presses), 1);
}

#[gpui_kit::test]
fn a_tooltip_sits_over_the_middle_of_its_control(cx: &mut TestAppContext) {
    let (window, _) =
        open(cx, |_, _, _| {
            div()
                .child(SoftIconButton::new("low", AppIcon::Folder, "Open Folder").filled())
                .child(
                    div().absolute().top(px(-70.)).left(px(300.)).child(
                        SoftIconButton::new("high", AppIcon::Folder, "Open Folder").filled(),
                    ),
                )
        });
    for (id, above) in [("low", true), ("high", false)] {
        step(cx, window, |window, cx| {
            window.hover(id, cx);
            assert!(window.try_find("tooltip").is_none(), "not at once");
        });
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        step(cx, window, |window, cx| {
            let (tooltip, control) = (window.find("tooltip"), window.find(id).bounds());
            assert_eq!(tooltip.label(), Some("Open Folder"));
            let tooltip = tooltip.bounds();
            assert!((tooltip.center().x - control.center().x).abs() <= px(1.));
            if above {
                assert_eq!(tooltip.bottom(), control.top() - px(7.));
            } else {
                assert_eq!(tooltip.top(), control.bottom() + px(7.));
            }
            window.pointer_move(point(px(700.), px(500.)), None, cx);
        });
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        step(cx, window, |window, _| {
            assert!(
                window.try_find("tooltip").is_none(),
                "gone with the pointer"
            );
        });
    }
}

#[gpui_kit::test]
fn a_chip_announces_its_count_and_reports_presses(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |_, _, cx| {
        SoftChip::new("all", "All")
            .count(128)
            .selected(true)
            .on_press(Host::presses(cx))
    });
    step(cx, window, |window, cx| {
        let chip = window.find("all");
        assert_eq!(chip.label(), Some("All 128"));
        assert_eq!(chip.checked(), Some(true));
        window.click("all", cx);
    });
    assert_eq!(log(cx, &host, |log| log.presses), 1);
}

#[gpui_kit::test]
fn a_segmented_control_reports_the_pressed_value(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |host, _, cx| {
        let value = host.log.text.last().cloned().unwrap_or("all".into());
        SoftSegmented::new("filter", value)
            .segment(Segment::new("all".into(), "All").count(30))
            .segment(Segment::new("marked".into(), "Bookmarks").count(3))
            .segment(Segment::icon_only("grid".into(), AppIcon::GridView, "Grid"))
            .on_change(Host::logs(cx, |log, value| log.text.push(value)))
    });
    step(cx, window, |window, cx| {
        let first = window.find_by_label("All 30");
        assert_eq!(first.checked(), Some(true));
        window.within("filter").click(1_usize, cx);
        assert_eq!(window.find_by_label("Bookmarks 3").checked(), Some(true));
        assert_eq!(window.find_by_label("All 30").checked(), Some(false));
        // Selecting changes the weight of the label, never the row's height.
        assert_eq!(
            window.find_by_label("All 30").bounds().size.height,
            first.bounds().size.height
        );
        window.within("filter").click(2_usize, cx);
        assert_eq!(window.find_by_label("Grid").checked(), Some(true));
    });
    assert_eq!(log(cx, &host, |log| log.text.clone()), ["marked", "grid"]);
}

/// A sort menu over two fields, starting at the name in ascending order.
fn sort_menu(host: &mut Host, cx: &Context<Host>) -> impl IntoElement + use<> {
    let value = host.log.text.last().cloned().unwrap_or("name".into());
    SoftSortMenu::new("sort", "Sort", value)
        .option("name".into(), "Name")
        .option("date".into(), "Folder Date")
        .descending(host.log.flags.last().copied().unwrap_or(false))
        .direction_labels("Ascending", "Descending")
        .on_change(Host::logs(cx, |log, value| log.text.push(value)))
        .on_descending_change(Host::logs(cx, |log, on| log.flags.push(on)))
}

#[gpui_kit::test]
fn sorting_picks_the_field_and_flips_the_direction_separately(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |host, _, cx| sort_menu(host, cx));
    step(cx, window, |window, cx| {
        assert_eq!(window.find("field").label(), Some("Sort: Name"));
        window.click("field", cx);
        let menu = window.find("menu");
        assert_eq!(menu.role(), Some(Role::Menu));
        // It hangs from the right edge of the button, a little below it.
        let field = window.find("field").bounds();
        assert_eq!(menu.bounds().right(), field.right());
        assert_eq!(menu.bounds().top(), field.bottom() + px(4.));
        assert_eq!(window.find_by_label("Name").checked(), Some(true));
        window.within("menu").click(1_usize, cx);
    });
    step(cx, window, |window, cx| {
        assert!(
            window.try_find("menu").is_none(),
            "choosing closes the menu"
        );
        assert_eq!(window.find("field").label(), Some("Sort: Folder Date"));
        assert_eq!(window.find("direction").label(), Some("Ascending"));
        window.click("direction", cx);
        assert_eq!(window.find("direction").label(), Some("Descending"));
    });
    log(cx, &host, |log| {
        assert_eq!(log.text, ["date"]);
        assert_eq!(log.flags, [true]);
    });
}

#[gpui_kit::test]
fn a_menu_is_worked_with_the_keyboard(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |host, _, cx| sort_menu(host, cx));
    step(cx, window, |window, cx| {
        window.press("tab", cx);
        assert_eq!(window.find("field").focused(), Some(true));
        window.press("enter", cx);
        // It opens on the current choice, so one step down is the next one.
        assert_eq!(window.find_by_label("Name").selected(), Some(true));
        window.press("down", cx);
        assert_eq!(window.find_by_label("Folder Date").selected(), Some(true));
        window.press("enter", cx);
        assert!(window.try_find("menu").is_none());
        assert_eq!(window.find("field").focused(), Some(true), "focus returns");
        window.press("space", cx);
        assert!(window.try_find("menu").is_some());
        window.press("escape", cx);
        assert!(window.try_find("menu").is_none());
    });
    assert_eq!(log(cx, &host, |log| log.text.clone()), ["date"]);
}

#[gpui_kit::test]
fn a_menu_closes_on_a_press_elsewhere_or_on_its_button(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |host, _, cx| sort_menu(host, cx));
    step(cx, window, |window, cx| {
        window.click("field", cx);
        assert!(window.try_find("menu").is_some());
        window.click("field", cx);
        assert!(
            window.try_find("menu").is_none(),
            "its own button closes it"
        );
        window.click("field", cx);
        assert!(window.try_find("menu").is_some());
        window.pointer_down(point(px(700.), px(500.)), MouseButton::Left, cx);
        assert!(window.try_find("menu").is_none(), "so does the page");
    });
}

#[gpui_kit::test]
fn a_menu_opens_from_elsewhere_and_skips_disabled_entries(cx: &mut TestAppContext) {
    let state = std::rc::Rc::new(std::cell::RefCell::new(None::<Entity<MenuState>>));
    let (window, host) = open(cx, {
        let state = state.clone();
        move |_, _, cx| {
            let state = state
                .borrow_mut()
                .get_or_insert_with(|| cx.new(|cx| MenuState::new(cx)))
                .clone();
            let presses = std::rc::Rc::new(Host::presses(cx));
            SoftMenu::new(
                "actions",
                SoftIconButton::new("more", AppIcon::More, "Actions"),
            )
            .state(&state)
            .items(move |_, _| {
                vec![
                    MenuItem::new("Copy", |_, _| {}).disabled(true),
                    MenuItem::separator(),
                    MenuItem::new("Reset", move |window, cx| presses(window, cx))
                        .icon(AppIcon::Restart),
                ]
            })
        }
    });
    step(cx, window, |window, cx| {
        let state = state.borrow().clone().expect("the page rendered");
        state.update(cx, |state, cx| state.open(window, cx));
        window.render_frame(cx);
        assert_eq!(window.find("more").expanded(), Some(true));
        window.within("menu").click(0_usize, cx);
        assert!(
            window.try_find("menu").is_some(),
            "a disabled entry does nothing"
        );
        window.press("down", cx);
        window.press("enter", cx);
        assert!(window.try_find("menu").is_none());
    });
    assert_eq!(log(cx, &host, |log| log.presses), 1);
}

#[gpui_kit::test]
fn a_switch_asks_for_the_other_value(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |host, _, cx| {
        let on = host.log.flags.last().copied().unwrap_or(false);
        div()
            .child(
                SoftSwitch::new("scroll", "Unlimited Scroll", on)
                    .on_change(Host::logs(cx, |log, on| log.flags.push(on))),
            )
            .child(
                SoftSwitch::new("locked", "Locked", true)
                    .disabled(true)
                    .on_change(Host::logs(cx, |log, on| log.flags.push(on))),
            )
    });
    step(cx, window, |window, cx| {
        let switch = window.find("scroll");
        assert_eq!(switch.role(), Some(Role::Switch));
        assert_eq!(switch.label(), Some("Unlimited Scroll"));
        assert_eq!(switch.checked(), Some(false));
        assert_eq!(switch.bounds().size.height, px(44.));
        window.click("scroll", cx);
        assert_eq!(window.find("scroll").checked(), Some(true));
        window.press("space", cx);
        assert_eq!(window.find("scroll").checked(), Some(false));
        window.click("locked", cx);
    });
    assert_eq!(log(cx, &host, |log| log.flags.clone()), [true, false]);
}

#[gpui_kit::test]
fn a_slider_reports_stepped_values_while_dragged(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |host, _, cx| {
        let value = host.log.numbers.last().copied().unwrap_or(0.);
        div().w(px(300.)).child(
            SoftSlider::new("gap", "Page Gap", value)
                .range(0., 80.)
                .step(5.)
                .on_change(Host::logs(cx, |log, value| log.numbers.push(value))),
        )
    });
    step(cx, window, |window, cx| {
        let slider = window.find_by_label("Page Gap");
        assert_eq!(slider.role(), Some(Role::Slider));
        assert_eq!(slider.bounds().size.height, px(44.));
        // From the thumb at the minimum, 21 px in, to the middle.
        let start = slider.bounds().left_center() + point(px(21.), px(0.));
        window.drag(start, slider.bounds().center(), cx);
        assert_eq!(
            window.find_by_label("Page Gap").numeric_value(),
            Some(40.),
            "the thumb follows the value the page stored"
        );
    });
    let values = log(cx, &host, |log| log.numbers.clone());
    assert_eq!(values.last(), Some(&40.));
    assert!(values.iter().all(|value| value % 5. == 0.), "{values:?}");
}

#[gpui_kit::test]
fn a_slider_moves_with_the_arrow_keys_and_jumps_on_its_track(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |host, _, cx| {
        let value = host.log.numbers.last().copied().unwrap_or(20.);
        div().w(px(300.)).child(
            SoftSlider::new("gap", "Page Gap", value)
                .range(0., 80.)
                .step(5.)
                .on_change(Host::logs(cx, |log, value| log.numbers.push(value))),
        )
    });
    step(cx, window, |window, cx| {
        window.press("tab", cx);
        for key in ["right", "left", "left", "end", "home"] {
            window.press(key, cx);
        }
        // The middle of the thumb stops 21 px before the edge.
        let track = window.find_by_label("Page Gap").bounds();
        window.pointer_down(
            track.right_center() - point(px(21.), px(0.)),
            MouseButton::Left,
            cx,
        );
        window.pointer_up(
            track.right_center() - point(px(21.), px(0.)),
            MouseButton::Left,
            cx,
        );
    });
    assert_eq!(
        log(cx, &host, |log| log.numbers.clone()),
        [25., 20., 15., 80., 0., 80.]
    );
}

#[gpui_kit::test]
fn a_slider_takes_a_value_the_page_changed(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |host, _, _| {
        let value = host.log.numbers.last().copied().unwrap_or(20.);
        SoftSlider::new("gap", "Page Gap", value).range(0., 80.)
    });
    step(cx, window, |_, _| {});
    cx.update(|cx| {
        host.update(cx, |host, cx| {
            host.log.numbers.push(60.);
            cx.notify();
        });
    });
    step(cx, window, |window, _| {
        let slider = window.find_by_label("Page Gap");
        assert_eq!(slider.numeric_value(), Some(60.));
    });
}

#[gpui_kit::test]
fn a_search_field_reports_typing_and_clears(cx: &mut TestAppContext) {
    let input = std::rc::Rc::new(std::cell::RefCell::new(None::<Entity<InputState>>));
    let (window, host) = open(cx, {
        let input = input.clone();
        move |_, window, cx| {
            let state = input
                .borrow_mut()
                .get_or_insert_with(|| {
                    cx.new(|cx| InputState::new(window, cx).placeholder("Search…"))
                })
                .clone();
            SearchField::new("search", &state, "Clear")
                .on_change(Host::logs(cx, |log, text| log.text.push(text)))
        }
    });
    step(cx, window, |window, cx| {
        assert!(window.try_find("clear").is_none(), "nothing to clear yet");
        window.click("input", cx);
        window.input("s", cx);
    });
    step(cx, window, |window, cx| window.input("e", cx));
    step(cx, window, |window, cx| {
        assert_eq!(window.find("input").value(), Some("se"));
        assert_eq!(window.find("clear").label(), Some("Clear"));
        window.click("clear", cx);
    });
    step(cx, window, |window, _| {
        assert_eq!(window.find("input").value().unwrap_or_default(), "");
        assert_eq!(window.find("input").focused(), Some(true), "ready to type");
        assert!(window.try_find("clear").is_none());
    });
    assert_eq!(log(cx, &host, |log| log.text.clone()), ["s", "se", ""]);
}

#[gpui_kit::test]
fn a_hover_card_opens_by_pointer_and_keyboard(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |_, _, cx| {
        div().w(px(200.)).child(
            HoverCard::new("card")
                .label("Twilight")
                .on_press(Host::presses(cx))
                .child(div().h(px(80.))),
        )
    });
    step(cx, window, |window, cx| {
        let resting = window.find("card").bounds();
        window.click("card", cx);
        window.press("enter", cx);
        // The surface lifts, but what takes the pointer does not move.
        assert_eq!(window.find("card").bounds(), resting);
        assert_eq!(window.find("card").label(), Some("Twilight"));
    });
    assert_eq!(log(cx, &host, |log| log.presses), 2);
}

#[gpui_kit::test]
fn a_progress_bar_announces_a_share_in_range(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        div()
            .child(SoftProgressBar::new(1.8).label("over", "Progress"))
            .child(SoftProgressBar::new(-1.).label("under", "Progress"))
            .child(SoftProgressBar::new(0.904).label("most", "Progress"))
    });
    step(cx, window, |window, _| {
        for (id, percent) in [("over", 100.), ("under", 0.), ("most", 90.)] {
            assert_eq!(window.find(id).numeric_value(), Some(percent), "{id}");
        }
    });
}

#[gpui_kit::test]
fn headings_are_headings(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        div()
            .child(PageHeading::new("Library").subtitle("12 Titles Saved"))
            .child(SectionHeading::new("Continue Reading"))
    });
    step(cx, window, |window, _| {
        let page = window.find_by_label("Library");
        assert_eq!(page.role(), Some(Role::Heading));
        assert_eq!(page.bounds().size.height, px(40.));
        assert_eq!(
            window
                .find_by_label("Continue Reading")
                .bounds()
                .size
                .height,
            px(26.)
        );
    });
}

#[gpui_kit::test]
fn back_to_top_is_a_large_target_only_while_visible(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |host, _, cx| {
        BackToTopButton::new("top", "Back to top", host.log.presses == 0)
            .on_press(Host::presses(cx))
    });
    step(cx, window, |window, cx| {
        let button = window.find("top");
        assert_eq!(button.label(), Some("Back to top"));
        assert!(button.bounds().size.width >= px(52.));
        assert!(button.bounds().size.height >= px(52.));
        window.click("top", cx);
        // Fading out, and already out of reach.
        window.click("top", cx);
    });
    cx.executor().advance_clock(Duration::from_millis(400));
    step(cx, window, |window, _| {
        assert!(window.try_find("top").is_none());
    });
    assert_eq!(log(cx, &host, |log| log.presses), 1);
}

#[gpui_kit::test]
fn a_confirmation_runs_only_when_confirmed(cx: &mut TestAppContext) {
    let (window, host) = open(cx, |_, _, cx| {
        let presses = std::rc::Rc::new(Host::presses(cx));
        SoftButton::new("ask", "Reset").on_press(move |window, cx| {
            let presses = presses.clone();
            let question = Confirm::new("Reset?", "Back to unread.", "Cancel", "Reset", {
                move |window, cx| presses(window, cx)
            });
            open_confirm(question, window, cx);
        })
    });
    let settle = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
    };
    for (answer, runs) in [("cancel", 0), ("confirm", 1)] {
        step(cx, window, |window, cx| window.click("ask", cx));
        settle(cx);
        step(cx, window, |window, cx| {
            assert!(window.has_active_dialog(cx));
            // A press beside the dialog is not an answer.
            window.pointer_down(point(px(5.), px(500.)), MouseButton::Left, cx);
            window.pointer_up(point(px(5.), px(500.)), MouseButton::Left, cx);
            assert!(window.has_active_dialog(cx));
            window.click(answer, cx);
        });
        settle(cx);
        step(cx, window, |window, cx| {
            assert!(!window.has_active_dialog(cx))
        });
        assert_eq!(log(cx, &host, |log| log.presses), runs, "{answer}");
    }
}

#[gpui_kit::test]
fn a_notice_stays_until_it_is_closed(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        SoftButton::new("say", "Say").on_press(|window, cx| {
            open_notice("It stayed", "The drive is gone.", "Close", window, cx);
        })
    });
    step(cx, window, |window, cx| window.click("say", cx));
    cx.executor().advance_clock(Duration::from_millis(600));
    step(cx, window, |window, cx| {
        assert!(window.has_active_dialog(cx));
        window.click("close", cx);
    });
    cx.executor().advance_clock(Duration::from_millis(600));
    step(cx, window, |window, cx| {
        assert!(!window.has_active_dialog(cx))
    });
}

#[gpui_kit::test]
fn mode_and_style_switch_our_palette_and_the_kits_theme_together(cx: &mut TestAppContext) {
    let (_, _) = open(cx, |_, _, _| div());
    cx.update(|cx| {
        for (style, mode, expected) in [
            (Style::Soft, Mode::Dark, &palette::DARK),
            (Style::Soft, Mode::Light, &palette::LIGHT),
            (Style::Graphite, Mode::Light, &palette::GRAPHITE_LIGHT),
            (Style::Graphite, Mode::Dark, &palette::GRAPHITE_DARK),
        ] {
            set_mode(mode, cx);
            // Changing the style leaves the mode as it is.
            set_style(style, cx);
            assert_eq!(comicrd_ui::mode(cx), mode);
            assert_eq!(cx.palette(), expected);
            let theme = cx.theme();
            for (kit, ours) in [
                (theme.background, expected.background),
                (theme.foreground, expected.foreground),
                (theme.primary, expected.primary),
                (theme.popover, expected.card),
                (theme.border, expected.border),
                (theme.accent, expected.secondary),
                (theme.danger, expected.destructive),
            ] {
                let close = |a: f32, b: f32| (a - b).abs() < 0.01;
                assert!(
                    close(kit.h, ours.h) && close(kit.s, ours.s) && close(kit.l, ours.l),
                    "{kit:?} {ours:?}"
                );
            }
            assert_eq!(theme.font_family, comicrd_ui::typography::FONT_FAMILY);
            assert_eq!(
                theme.mono_font_family,
                comicrd_ui::typography::MONO_FONT_FAMILY
            );
            let radius = if style == Style::Soft { 10. } else { 6. };
            assert_eq!(theme.radius, px(radius));
        }
    });
}

#[gpui_kit::test]
fn a_window_that_is_open_takes_the_other_style(cx: &mut TestAppContext) {
    let (window, _) = open(cx, |_, _, _| {
        div()
            .child(SoftButton::new("button", "Label"))
            .child(SoftButton::new("large", "Label").large())
            .child(SoftIconButton::new("icon", AppIcon::Star, "Star").round())
            .child(SoftSwitch::new("switch", "Switch", true))
            .child(PageHeading::new("Library"))
    });
    for (style, control, large) in [
        (Style::Soft, 44., 52.),
        (Style::Graphite, 40., 44.),
        (Style::Soft, 44., 52.),
    ] {
        cx.update(|cx| set_style(style, cx));
        step(cx, window, |window, _| {
            for (id, height) in [
                ("button", control),
                ("large", large),
                ("icon", control),
                ("switch", control),
            ] {
                let found = window.find(id).bounds().size.height;
                assert_eq!(found, px(height), "{id} in {style:?}");
            }
        });
    }
}

#[gpui_kit::test]
fn every_icon_is_in_the_asset_source(_: &mut TestAppContext) {
    use gpui_kit::{AssetSource as _, component::IconNamed as _};

    assert_eq!(AppIcon::ALL.len(), 51);
    for icon in AppIcon::ALL {
        let svg = comicrd_ui::Assets.load(&icon.path());
        assert!(matches!(svg, Ok(Some(_))), "{icon:?}");
    }
    // The Kit's own components keep their icons.
    assert!(matches!(
        comicrd_ui::Assets.load("icons/loader.svg"),
        Ok(Some(_))
    ));
}
