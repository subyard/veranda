//! The only way to show and to close a dialog of the window.
//!
//! libadwaita 1.5 opens a dialog two frames after it was presented, whatever happened until then.
//! A dialog that was closed in between comes back without its window knowing of it, and closing
//! it once more ends the program. A first presentation just forgets that it was to be closed. So
//! a dialog stays until it is really open, whoever wants to close it, and is closed then.
//! The opening itself can also move the focus on to the next control, such as from a field to
//! the button in it or to `Cancel`, so the first focus is held until then.
use adw::prelude::*;
use gtk::glib;
use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::Rc;

/// The dialog opens itself on the second frame, and callbacks of one frame run in no given order.
const FRAMES: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// It is on its way to the screen; `leave` tells that somebody closed it meanwhile.
    Opening {
        leave: bool,
    },
    Open,
    /// It leaves the screen, or it was never on it.
    Gone,
}

#[derive(Clone)]
pub struct Popup<D = adw::Dialog> {
    dialog: D,
    state: Rc<Cell<State>>,
    /// Takes the focus when the dialog is closed; before that no key press gets out of it.
    next: Rc<glib::WeakRef<gtk::Widget>>,
    /// Has the focus when the dialog is open.
    first: Rc<glib::WeakRef<gtk::Widget>>,
}

impl<D: IsA<adw::Dialog> + IsA<gtk::Widget>> Popup<D> {
    /// The user can close it at any time, which is remembered until it is open.
    pub fn new(dialog: D) -> Self {
        let popup = Self::question(dialog);
        let state = popup.state.clone();
        popup.dialog.connect_close_attempt(move |_| {
            if matches!(state.get(), State::Opening { .. }) {
                state.set(State::Opening { leave: true });
            }
        });
        let state = popup.state.clone();
        popup.dialog.connect_map(move |dialog| {
            dialog.set_can_close(!matches!(state.get(), State::Opening { .. }));
        });
        popup
    }
    /// An alert closes for each of its answers, so it cannot refuse that. It is shown only once,
    /// where closing it early does no harm.
    pub fn question(dialog: D) -> Self {
        let state = Rc::new(Cell::new(State::Gone));
        let tick = Rc::new(RefCell::new(None::<gtk::TickCallbackId>));
        let mapped = state.clone();
        let first = Rc::new(glib::WeakRef::<gtk::Widget>::new());
        let held = first.clone();
        dialog.connect_map(move |dialog| {
            mapped.set(State::Opening { leave: false });
            let (state, first, frames) = (mapped.clone(), held.clone(), Cell::new(0));
            let id = dialog.add_tick_callback(move |dialog, _| {
                frames.set(frames.get() + 1);
                let stays = matches!(state.get(), State::Opening { leave: false });
                if let Some(first) = first.upgrade().filter(|_| stays) {
                    if dialog.root().and_then(|root| root.focus()).as_ref() != Some(&first) {
                        first.grab_focus();
                    }
                }
                if frames.get() < FRAMES {
                    return glib::ControlFlow::Continue;
                }
                let State::Opening { leave } = state.get() else {
                    return glib::ControlFlow::Break;
                };
                state.set(State::Open);
                dialog.set_can_close(true);
                if leave {
                    dialog.close();
                }
                glib::ControlFlow::Break
            });
            if let Some(old) = tick.replace(Some(id)) {
                old.remove();
            }
        });
        let closed = state.clone();
        let next = Rc::new(glib::WeakRef::<gtk::Widget>::new());
        let focus = next.clone();
        dialog.connect_closed(move |_| {
            closed.set(State::Gone);
            if let Some(next) = focus.upgrade() {
                focus.set(None);
                next.grab_focus();
            }
        });
        Self {
            dialog,
            state,
            next,
            first,
        }
    }
    /// Shows it with the focus on `first`.
    pub fn present_on(&self, parent: &impl IsA<gtk::Widget>, first: &impl IsA<gtk::Widget>) {
        let first = first.upcast_ref::<gtk::Widget>();
        self.dialog.set_focus(Some(first));
        self.present(parent);
        first.grab_focus();
        // A row gives it to the text in it.
        let focus = first.root().and_then(|root| root.focus());
        let focus = focus.filter(|focus| focus.is_ancestor(first));
        self.first.set(Some(focus.as_ref().unwrap_or(first)));
    }
    /// Shows it, also if it is leaving the screen or was about to.
    pub fn present(&self, parent: &impl IsA<gtk::Widget>) {
        self.next.set(None);
        match self.state.get() {
            State::Opening { .. } => self.state.set(State::Opening { leave: false }),
            State::Gone if self.dialog.parent().is_some() => self.state.set(State::Open),
            _ => {}
        }
        self.dialog.present(Some(parent));
    }
    /// For a button inside it, which must not keep it alive.
    pub fn closer(&self) -> impl Fn() + 'static {
        let dialog = self.dialog.downgrade();
        let (state, next) = (self.state.clone(), self.next.clone());
        let first = self.first.clone();
        move || {
            if let Some(dialog) = dialog.upgrade() {
                let (state, next) = (state.clone(), next.clone());
                let popup = Self {
                    dialog,
                    state,
                    next,
                    first: first.clone(),
                };
                popup.close();
            }
        }
    }
    /// Closes it once; nothing happens if it is closed. libadwaita 1.5 aborts for a dialog that
    /// was closed one frame before it opened, came back by itself and is closed again.
    pub fn close(&self) {
        match self.state.get() {
            State::Opening { .. } => self.state.set(State::Opening { leave: true }),
            State::Open => {
                self.dialog.close();
            }
            State::Gone => {}
        }
    }
    /// The same for a dialog that is shown, with the control that has the focus after it.
    pub fn leave_for(&self, next: &impl IsA<gtk::Widget>) {
        self.next.set(Some(next.upcast_ref()));
        self.close();
    }
}

impl<D> Deref for Popup<D> {
    type Target = D;
    fn deref(&self) -> &D {
        &self.dialog
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < end, "the dialog did not follow");
            glib::MainContext::default().iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// With libadwaita 1.5 a bare dialog that is closed on the second frame ends the process.
    #[test]
    #[ignore = "requires isolated GTK display; run exact owning test single-threaded"]
    fn a_dialog_closes_once_on_whatever_frame_and_by_whomever() {
        gtk::init().unwrap();
        adw::init().unwrap();
        let window = adw::Window::builder()
            .default_width(600)
            .default_height(400)
            .build();
        let next = gtk::Button::new();
        window.set_content(Some(&next));
        window.present();
        let (field, other) = (adw::PasswordEntryRow::new(), gtk::Button::new());
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&field);
        content.append(&other);
        let popup = Popup::new(adw::Dialog::builder().child(&content).build());
        let closed = Rc::new(Cell::new(0));
        let count = closed.clone();
        popup.connect_closed(move |_| count.set(count.get() + 1));
        type Close = fn(&Popup);
        let by_program: Close = Popup::close;
        // Escape and the button of the header come this way.
        let by_user: Close = |popup| {
            popup.dialog.close();
        };
        let mut expected = 0;
        for frame in 0..6 {
            for (first, second) in [
                (by_program, by_program),
                (by_program, by_user),
                (by_user, by_program),
                (by_user, by_user),
            ] {
                popup.present(&window);
                let (left, closing) = (Rc::new(Cell::new(frame)), popup.clone());
                let close = move || {
                    first(&closing);
                    second(&closing);
                };
                if frame == 0 {
                    close();
                } else {
                    let left = left.clone();
                    popup.add_tick_callback(move |_, _| {
                        left.set(left.get() - 1);
                        if left.get() > 0 {
                            return glib::ControlFlow::Continue;
                        }
                        close();
                        glib::ControlFlow::Break
                    });
                }
                expected += 1;
                wait(|| left.get() == 0 && popup.parent().is_none());
                assert_eq!(closed.get(), expected, "closed on frame {frame}");
                popup.close();
                assert_eq!(closed.get(), expected);
            }
        }
        // Shown again before it left: it stays, and can be closed after that.
        popup.present(&window);
        popup.close();
        popup.present(&window);
        wait(|| popup.state.get() == State::Open);
        assert_eq!(closed.get(), expected);
        popup.close();
        popup.present(&window);
        assert_eq!(popup.state.get(), State::Open);
        popup.close();
        wait(|| popup.parent().is_none());
        assert_eq!(closed.get(), expected + 2);
        // The keyboard goes where the program sends it, also if the dialog was not open yet.
        popup.present(&window);
        popup.leave_for(&next);
        wait(|| popup.parent().is_none());
        assert!(next.is_focus());
        // The focus is where it belongs when the dialog is open, whatever moved it meanwhile.
        fn button(inside: &gtk::Widget) -> Option<gtk::Widget> {
            let mut children =
                std::iter::successors(inside.first_child(), |one| one.next_sibling());
            children.find_map(|one| match one.is::<gtk::Button>() && one.is_visible() {
                true => Some(one),
                false => button(&one),
            })
        }
        let shows = button(field.upcast_ref()).expect("the field has a button");
        let moves = [other.upcast(), shows];
        for (frame, other) in (1..FRAMES).flat_map(|frame| moves.iter().map(move |to| (frame, to)))
        {
            popup.present_on(&window, &field);
            let (other, left) = (other.clone(), Cell::new(frame));
            popup.add_tick_callback(move |_, _| {
                left.set(left.get() - 1);
                if left.get() > 0 {
                    return glib::ControlFlow::Continue;
                }
                assert!(other.grab_focus());
                glib::ControlFlow::Break
            });
            wait(|| popup.state.get() == State::Open);
            let focus = RootExt::focus(&window).unwrap();
            assert_eq!(field.delegate().and_upcast(), Some(focus), "frame {frame}");
            popup.close();
            wait(|| popup.parent().is_none());
        }
    }
}
