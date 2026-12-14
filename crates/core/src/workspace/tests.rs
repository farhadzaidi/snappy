use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::geometry::{Point, Rect};
use crate::window::WindowId;

const DISPLAY: Rect = Rect::new(0.0, 0.0, 1440.0, 900.0);
const AREA: Rect = Rect::new(0.0, 25.0, 1440.0, 875.0);
const ONE: Rect = Rect::new(100.0, 100.0, 600.0, 400.0);
const TWO: Rect = Rect::new(200.0, 150.0, 500.0, 300.0);
const THREE: Rect = Rect::new(300.0, 200.0, 400.0, 300.0);
/// A display wide enough that spots parked at for `DISPLAY` are in view on it.
const WIDER: Rect = Rect::new(0.0, 0.0, 3000.0, 900.0);
/// A spot off the left of every display, as a hide would send a window to.
const OFF_LEFT: Point = Point::new(-900.0, 0.0);
/// A minimized window's frame reported off screen, as Windows keeps a minimized window.
const MINIMIZED_OFF_SCREEN: Rect = Rect::new(-32000.0, -32000.0, 160.0, 28.0);

/// Windows as the platform has them, which visits read and move.
#[derive(Default)]
struct World {
    frames: BTreeMap<WindowId, Rect>,
    /// Full screen or showing a sheet.
    busy: BTreeSet<WindowId>,
    minimized: BTreeSet<WindowId>,
    on_parking_desktop: BTreeSet<WindowId>,
    /// Their apps take every move and ignore it.
    refusing: BTreeSet<WindowId>,
    /// Their apps queue every move and apply it only when told to (`answer`).
    lagging: BTreeSet<WindowId>,
    queued: Vec<(WindowId, Point, bool)>,
    policy: Option<ParkingPolicy>,
}

impl World {
    fn with(windows: &[(u64, Rect)]) -> Self {
        Self {
            frames: windows
                .iter()
                .map(|(id, frame)| (WindowId(*id), *frame))
                .collect(),
            ..Self::default()
        }
    }

    fn policy(&self) -> ParkingPolicy {
        self.policy.unwrap_or(ParkingPolicy::CornerSliver)
    }

    fn facts(&self, window: WindowId) -> WindowFacts {
        WindowFacts {
            frame: self.frames[&window],
            movable: !self.busy.contains(&window),
            minimized: self.minimized.contains(&window),
            on_parking_desktop: self.on_parking_desktop.contains(&window),
        }
    }

    fn place(&mut self, window: WindowId, origin: Point, hidden: bool) {
        if self.refusing.contains(&window) {
            return;
        }
        if self.lagging.contains(&window) {
            self.queued.push((window, origin, hidden));
            return;
        }
        self.apply(window, origin, hidden);
    }

    fn apply(&mut self, window: WindowId, origin: Point, hidden: bool) {
        if (self.policy().moves_windows() || !hidden)
            && let Some(frame) = self.frames.get_mut(&window)
        {
            *frame = frame.with_origin(origin);
        }
        if self.policy().moves_windows() {
            return;
        }
        if hidden {
            self.on_parking_desktop.insert(window);
        } else {
            self.on_parking_desktop.remove(&window);
        }
    }

    /// The lagging apps apply their oldest queued move.
    fn answer_one(&mut self) {
        if !self.queued.is_empty() {
            let (window, origin, hidden) = self.queued.remove(0);
            self.apply(window, origin, hidden);
        }
    }

    fn origin(&self, id: u64) -> Point {
        self.frames[&WindowId(id)].origin()
    }
}

/// One visit as the engine makes it: read, decide, record ahead of the effect, act, read
/// back. Returns what was decided and whether it was carried out.
fn visit(session: &mut Session, world: &mut World, id: u64, goal: &Goal) -> (Placement, bool) {
    let window = WindowId(id);
    let displays = [DISPLAY];
    session.observe(window, &world.facts(window), &displays);
    let placement = session.placement(window, goal, &world.facts(window), &displays);
    session.begin(window, goal, placement, &[]);
    let reached = match placement {
        Placement::Hide(origin) | Placement::Show(origin) => {
            world.place(window, origin, matches!(placement, Placement::Hide(_)));
            session.read_back(window, placement, &world.facts(window), &displays)
        }
        Placement::Leave(_) => false,
        Placement::RecordShown | Placement::RecordHidden(_) | Placement::Stays => {
            if placement == Placement::RecordShown {
                session.record_shown(window, world.frames[&window]);
            }
            session.mark_checked(window);
            true
        }
    };
    (placement, reached)
}

/// Visit every window the session says needs it, once, and return what was left and why.
fn carry_out(session: &mut Session, world: &mut World) -> BTreeMap<u64, Left> {
    let mut left = BTreeMap::new();
    for window in session.needs_visit() {
        match visit(session, world, window.0, &Goal::Reconcile) {
            (Placement::Leave(why), _) => {
                left.insert(window.0, why);
            }
            (_, false) => {
                left.insert(window.0, Left::Refused);
            }
            _ => {}
        }
    }
    left
}

fn session_with(world: &World, members: &[(u64, &str)]) -> Session {
    let mut session = Session::new("one", world.policy());
    for (id, workspace) in members {
        let window = WindowId(*id);
        session.enroll(window, Member::shown(*workspace, world.frames[&window]));
    }
    session
}

fn two_windows() -> World {
    World::with(&[(1, ONE), (2, TWO)])
}

fn parked(world: &World, id: u64) -> bool {
    is_parked(
        world.policy(),
        world.frames[&WindowId(id)],
        &[DISPLAY],
        world.on_parking_desktop.contains(&WindowId(id)),
    )
}

fn switch(session: &mut Session, world: &mut World, target: &str) -> BTreeMap<u64, Left> {
    session.switch(target, &[]);
    carry_out(session, world)
}

// MARK: Switching

#[test]
fn switching_parks_and_restores_exact_frames() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    // Window 2 starts out of step: its workspace isn't showing.
    assert!(carry_out(&mut session, &mut world).is_empty());
    assert!(parked(&world, 2));

    assert!(switch(&mut session, &mut world, "two").is_empty());
    assert!(parked(&world, 1));
    assert_eq!(world.frames[&WindowId(2)], TWO);
    assert!(switch(&mut session, &mut world, "one").is_empty());
    assert_eq!(world.frames[&WindowId(1)], ONE);
    assert!(parked(&world, 2));
}

#[test]
fn a_change_visits_windows_to_show_first_and_never_hidden_tabs() {
    let mut world = World::with(&[(1, ONE), (2, TWO), (3, THREE)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "two"), (3, "two")]);
    session.update_tabs(&[group(2, &[3])], &[WindowId(2), WindowId(3)]);
    carry_out(&mut session, &mut world);
    session.switch("two", &[]);
    assert_eq!(
        session.needs_visit(),
        vec![WindowId(2), WindowId(1)],
        "window 2 shows first; tab 3 never alone"
    );
}

#[test]
fn a_window_whose_app_ignores_moves_stays_recorded_where_it_is_and_the_rest_switch() {
    let mut world = World::with(&[(1, ONE), (2, TWO), (3, THREE)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "one"), (3, "two")]);
    carry_out(&mut session, &mut world);
    world.refusing.insert(WindowId(1));

    let left = switch(&mut session, &mut world, "two");
    assert_eq!(left, BTreeMap::from([(1, Left::Refused)]));
    assert_eq!(world.frames[&WindowId(1)], ONE, "it stays");
    assert!(parked(&world, 2));
    assert_eq!(world.frames[&WindowId(3)], THREE);
    assert_eq!(
        session.member(WindowId(1)).unwrap().parked,
        None,
        "recorded where it was seen"
    );
    assert!(!session.in_step(WindowId(1)), "still to be placed");
    assert_eq!(session.active(), "two");
}

#[test]
fn a_window_with_a_dialog_is_left_and_placed_once_the_dialog_closes() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    world.busy.insert(WindowId(1));
    assert_eq!(
        switch(&mut session, &mut world, "two"),
        BTreeMap::from([(1, Left::CantMove)])
    );
    assert_eq!(world.frames[&WindowId(2)], TWO, "the rest switched");

    world.busy.clear();
    assert!(carry_out(&mut session, &mut world).is_empty());
    assert!(parked(&world, 1));
}

#[test]
fn repeated_partial_switches_never_drift() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    for round in 0..5 {
        if round % 2 == 0 {
            world.refusing.insert(WindowId(1));
        } else {
            world.refusing.clear();
        }
        switch(&mut session, &mut world, "two");
        switch(&mut session, &mut world, "one");
    }
    world.refusing.clear();
    carry_out(&mut session, &mut world);
    assert_eq!(world.frames[&WindowId(1)], ONE);
    assert_eq!(session.member(WindowId(1)).unwrap().frame, ONE);
    assert_eq!(session.member(WindowId(2)).unwrap().frame, TWO);
}

#[test]
fn deleting_a_workspace_moves_its_windows_and_shows_them_when_it_was_active() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    session.remove_workspace("one", "two");
    assert_eq!(session.active(), "two");
    assert!(carry_out(&mut session, &mut world).is_empty());
    assert_eq!(world.frames[&WindowId(2)], TWO);
    assert_eq!(world.frames[&WindowId(1)], ONE);
    assert_eq!(session.member(WindowId(1)).unwrap().workspace, "two");
}

// MARK: Observing

#[test]
fn a_window_still_at_its_spot_counts_as_hidden_after_new_displays_make_it_an_ordinary_position() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    let spot = world.origin(2);
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[WIDER]);
    assert_eq!(session.member(WindowId(2)).unwrap().parked, Some(spot));
    assert_eq!(
        session.member(WindowId(2)).unwrap().frame,
        TWO,
        "its spot never becomes its home"
    );
}

#[test]
fn a_window_its_app_brings_back_keeps_its_home() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    world
        .frames
        .insert(WindowId(2), Rect::new(400.0, 300.0, 500.0, 300.0));
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[DISPLAY]);
    let member = session.member(WindowId(2)).unwrap();
    assert_eq!(member.parked, None);
    assert_eq!(member.frame, TWO);
    assert!(!session.in_step(WindowId(2)));
}

#[test]
fn a_window_believed_shown_takes_its_home_from_where_it_is_seen() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one")]);
    world.frames.insert(WindowId(1), THREE);
    session.observe(WindowId(1), &world.facts(WindowId(1)), &[DISPLAY]);
    assert_eq!(session.member(WindowId(1)).unwrap().frame, THREE);
}

#[test]
fn a_window_moved_then_minimized_comes_back_where_it_was_moved_to() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "one")]);
    world.frames.insert(WindowId(2), THREE);
    world.minimized.insert(WindowId(2));
    switch(&mut session, &mut world, "two");
    let member = session.member(WindowId(2)).unwrap();
    assert!(member.parked.is_some(), "recorded hidden without moving");
    assert_eq!(member.frame, THREE);
    assert_eq!(
        visit(&mut session, &mut world, 2, &Goal::Restore),
        (Placement::RecordShown, true),
        "quitting leaves it where it was moved to"
    );
    assert_eq!(world.frames[&WindowId(2)], THREE);
}

#[test]
fn a_minimized_window_changes_its_record_only_when_seen_hidden() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    world.minimized.insert(WindowId(2));
    carry_out(&mut session, &mut world);
    let member = session.member(WindowId(2)).unwrap();
    assert!(member.parked.is_some(), "recorded hidden without moving");
    assert_eq!(world.frames[&WindowId(2)], TWO);
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[DISPLAY]);
    assert!(
        session.member(WindowId(2)).unwrap().parked.is_some(),
        "a minimized frame isn't on screen"
    );

    session.switch("two", &[]);
    assert_eq!(
        carry_out(&mut session, &mut world).get(&2),
        Some(&Left::Minimized)
    );
    world.minimized.clear();
    carry_out(&mut session, &mut world);
    assert!(session.shows(WindowId(2)));
}

#[test]
fn a_minimized_window_reported_off_screen_isnt_seen_hidden_and_needs_no_restoring() {
    let mut world = two_windows();
    world.policy = Some(ParkingPolicy::OffScreen);
    let mut session = session_with(&world, &[(1, "one"), (2, "one")]);
    // A minimized frame reported off screen, as Windows reads one when its placement can't be.
    world.minimized.insert(WindowId(2));
    world.frames.insert(WindowId(2), MINIMIZED_OFF_SCREEN);
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[DISPLAY]);
    assert_eq!(session.member(WindowId(2)).unwrap().parked, None);
    assert_eq!(
        session.member(WindowId(2)).unwrap().frame,
        TWO,
        "an off-screen minimized frame never becomes its home"
    );
    assert_eq!(
        visit(&mut session, &mut world, 2, &Goal::Restore),
        (Placement::Stays, true),
        "quitting finds nothing to bring back"
    );
}

#[test]
fn a_minimized_window_keeps_its_home_while_no_display_is_known() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one")]);
    world.minimized.insert(WindowId(1));
    world.frames.insert(WindowId(1), THREE);
    session.observe(WindowId(1), &world.facts(WindowId(1)), &[]);
    assert_eq!(session.member(WindowId(1)).unwrap().frame, ONE);
}

#[test]
fn a_window_minimized_before_its_late_hide_lands_is_seen_hidden_and_brought_back() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    world.lagging.insert(WindowId(2));
    carry_out(&mut session, &mut world);
    assert_eq!(
        session.member(WindowId(2)).unwrap().parked,
        None,
        "not seen to land"
    );
    world.minimized.insert(WindowId(2));
    world.answer_one();
    let spot = session.member(WindowId(2)).unwrap().pending[0];
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[DISPLAY]);
    assert_eq!(session.member(WindowId(2)).unwrap().parked, Some(spot));
    assert_eq!(
        session.member(WindowId(2)).unwrap().frame,
        TWO,
        "its home is kept"
    );
    world.lagging.clear();
    assert_eq!(
        visit(&mut session, &mut world, 2, &Goal::Restore),
        (Placement::Show(TWO.origin()), true),
        "quitting brings it back"
    );
}

// MARK: Pending spots

#[test]
fn a_hide_keeps_its_spot_pending_until_a_show_sent_after_it_is_seen_to_land() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    world.lagging.insert(WindowId(2));
    assert_eq!(
        carry_out(&mut session, &mut world).get(&2),
        Some(&Left::Refused),
        "not seen to land"
    );
    let spot = parking_origin(ParkingPolicy::CornerSliver, TWO, &[DISPLAY]).unwrap();
    assert_eq!(session.member(WindowId(2)).unwrap().pending, vec![spot]);
    assert_eq!(session.member(WindowId(2)).unwrap().parked, None);
    assert_eq!(
        journal_spots(&session, 2),
        (None, vec![spot]),
        "journaled though seen shown"
    );

    session.switch("two", &[]);
    carry_out(&mut session, &mut world);
    world.answer_one();
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[DISPLAY]);
    assert_eq!(
        session.member(WindowId(2)).unwrap().parked,
        Some(spot),
        "the late landing is seen"
    );
    assert!(!session.in_step(WindowId(2)), "and shown again");
    world.lagging.clear();
    carry_out(&mut session, &mut world);
    assert_eq!(world.frames[&WindowId(2)], TWO);
    assert!(
        session.member(WindowId(2)).unwrap().pending.is_empty(),
        "the show landed after the hide, so no hide is left to land"
    );
    assert_eq!(journal_spots(&session, 2), (None, vec![]));
}

#[test]
fn a_spot_reached_by_a_queued_hide_after_a_later_show_is_still_journaled() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    world.lagging.insert(WindowId(2));
    carry_out(&mut session, &mut world);
    session.switch("two", &[]);
    carry_out(&mut session, &mut world);
    session.switch("one", &[]);
    carry_out(&mut session, &mut world);
    // Every queued move lands in order; whatever the order, every spot is journaled.
    let mut landed_hidden = 0;
    while !world.queued.is_empty() {
        world.answer_one();
        if parked(&world, 2) {
            landed_hidden += 1;
            let (_, pending) = journal_spots(&session, 2);
            assert!(
                pending
                    .iter()
                    .any(|spot| sits_at(world.frames[&WindowId(2)], *spot))
            );
        }
    }
    assert!(landed_hidden > 0, "some queued hide landed");
}

#[test]
fn a_window_at_a_pending_spot_that_is_an_ordinary_position_now_is_seen_shown() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    let spot = session.member(WindowId(2)).unwrap().pending[0];
    // Its app showed it itself, so no show Snappy sent is known to have landed.
    session.switch("two", &[]);
    world.frames.insert(WindowId(2), TWO);
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[DISPLAY]);
    assert_eq!(session.member(WindowId(2)).unwrap().pending, vec![spot]);
    world.frames.insert(WindowId(2), TWO.with_origin(spot));
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[WIDER]);
    assert_eq!(session.member(WindowId(2)).unwrap().parked, None);
}

#[test]
fn desktop_parking_keeps_one_pending_marker_and_asks_the_platform_whether_a_window_is_hidden() {
    let mut world = two_windows();
    world.policy = Some(ParkingPolicy::Desktop);
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    assert!(world.on_parking_desktop.contains(&WindowId(2)));
    assert_eq!(world.frames[&WindowId(2)], TWO, "the frame never moves");

    session.switch("two", &[]);
    carry_out(&mut session, &mut world);
    assert!(session.shows(WindowId(2)), "back at its old coordinates is shown");
    world.frames.insert(WindowId(2), THREE);
    session.switch("one", &[]);
    carry_out(&mut session, &mut world);
    assert_eq!(session.member(WindowId(2)).unwrap().pending.len(), 1);
}

#[test]
fn desktop_parking_hides_again_a_window_brought_to_the_current_desktop() {
    let mut world = two_windows();
    world.policy = Some(ParkingPolicy::Desktop);
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    world.on_parking_desktop.remove(&WindowId(2));
    let (placement, reached) = visit(&mut session, &mut world, 2, &Goal::Reconcile);
    assert!(matches!(placement, Placement::Hide(_)) && reached);
}

// MARK: Displays

/// Where a display change might leave a window: mostly off the right edge, its title bar
/// still in reach.
const MOSTLY_OFF: Rect = Rect::new(1300.0, 700.0, 600.0, 400.0);
/// Off the right edge with too little of its title bar on the display to grab.
const OUT_OF_REACH: Rect = Rect::new(1420.0, 300.0, 600.0, 400.0);

#[test]
fn new_displays_leave_shown_windows_where_the_system_put_them() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    world.frames.insert(WindowId(1), MOSTLY_OFF);
    session.set_displays(&[AREA]);
    assert_eq!(session.needs_visit().len(), 2, "every window is checked");
    assert!(carry_out(&mut session, &mut world).is_empty());
    assert_eq!(world.frames[&WindowId(1)], MOSTLY_OFF);
    assert_eq!(
        session.member(WindowId(1)).unwrap().frame,
        MOSTLY_OFF,
        "its home is where it was seen"
    );
    assert!(parked(&world, 2), "hidden windows are hidden again");
    assert!(session.needs_visit().is_empty());
}

#[test]
fn a_shown_window_with_no_reachable_title_bar_is_pulled_in() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    world.frames.insert(WindowId(1), OUT_OF_REACH);
    session.set_displays(&[AREA]);
    assert!(carry_out(&mut session, &mut world).is_empty());
    let frame = world.frames[&WindowId(1)];
    assert!(AREA.contains_rect(frame), "pulled into the work area: {frame:?}");
    assert!(session.needs_visit().is_empty());
}

#[test]
fn a_hide_left_where_wider_displays_show_the_old_spot_isnt_reached() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    let wider = [Rect::new(0.0, 0.0, 2560.0, 1440.0)];
    session.set_displays(&[Rect::new(0.0, 25.0, 2560.0, 1415.0)]);
    let window = WindowId(2);
    let facts = world.facts(window);
    session.observe(window, &facts, &wider);
    let placement = session.placement(window, &Goal::Reconcile, &facts, &wider);
    assert!(matches!(placement, Placement::Hide(_)), "the old spot is in view");

    // Its app takes the hide and ignores it.
    session.observe(window, &facts, &wider);
    assert!(!session.reached(placement, &facts, &wider));
}

#[test]
fn a_window_that_cant_move_stays_unchecked_for_the_next_change() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    world.frames.insert(WindowId(1), OUT_OF_REACH);
    world.busy.insert(WindowId(1));
    session.set_displays(&[AREA]);
    carry_out(&mut session, &mut world);
    assert_eq!(session.needs_visit(), vec![WindowId(1)]);
}

#[test]
fn a_window_moved_during_a_change_waits_for_a_read_after_the_move() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "one")]);
    carry_out(&mut session, &mut world);
    session.mark_moved(WindowId(1));
    session.mark_moved(WindowId(2));
    assert!(session.moved_since_read(WindowId(1)));
    assert_eq!(session.needs_visit(), vec![WindowId(1), WindowId(2)]);

    session.begin_read(WindowId(1));
    visit(&mut session, &mut world, 1, &Goal::Reconcile);
    assert!(!session.moved_since_read(WindowId(1)));
    assert_eq!(
        session.moved_since_visited(),
        vec![WindowId(2)],
        "not read since it moved"
    );
    session.forget_moves();
    assert!(session.moved_since_visited().is_empty());
    assert!(session.is_unchecked(WindowId(2)), "still to be looked at");
}

// MARK: Restoring and sending

#[test]
fn restoring_shows_every_hidden_window_minimized_or_not() {
    let mut world = World::with(&[(1, ONE), (2, TWO), (3, THREE)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "two"), (3, "two")]);
    world.minimized.insert(WindowId(3));
    carry_out(&mut session, &mut world);
    for id in [2, 3] {
        let (_, reached) = visit(&mut session, &mut world, id, &Goal::Restore);
        assert!(reached);
    }
    assert_eq!(world.frames[&WindowId(2)], TWO);
    assert!(
        session.member(WindowId(3)).unwrap().parked.is_none(),
        "found at home and recorded shown"
    );
}

#[test]
fn restoring_a_minimized_window_parked_away_moves_it_home() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    carry_out(&mut session, &mut world);
    world.minimized.insert(WindowId(2));
    let (placement, reached) = visit(&mut session, &mut world, 2, &Goal::Restore);
    assert_eq!(placement, Placement::Show(TWO.origin()));
    assert!(reached);
    assert_eq!(session.member(WindowId(2)).unwrap().parked, None);
}

#[test]
fn sending_hides_a_window_for_another_workspace_without_switching() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "one")]);
    let (placement, reached) = visit(&mut session, &mut world, 2, &Goal::Send("two".into()));
    assert!(matches!(placement, Placement::Hide(_)) && reached);
    assert_eq!(session.member(WindowId(2)).unwrap().workspace, "two");
    assert!(session.in_step(WindowId(2)));
    assert_eq!(session.active(), "one");

    world.minimized.insert(WindowId(1));
    let (placement, _) = visit(&mut session, &mut world, 1, &Goal::Send("two".into()));
    assert!(
        matches!(placement, Placement::RecordHidden(_)),
        "a minimized window isn't moved"
    );
    assert_eq!(
        visit(&mut session, &mut world, 1, &Goal::Send("one".into())).0,
        Placement::Stays
    );
}

#[test]
fn a_window_with_a_dialog_isnt_sent() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one")]);
    world.busy.insert(WindowId(1));
    let (placement, _) = visit(&mut session, &mut world, 1, &Goal::Send("two".into()));
    assert_eq!(placement, Placement::Leave(Left::CantMove));
    assert_eq!(session.member(WindowId(1)).unwrap().workspace, "one");
}

// MARK: Tabs

fn group(shown: u64, hidden: &[u64]) -> Tabs {
    Tabs {
        shown: WindowId(shown),
        hidden: hidden.iter().copied().map(WindowId).collect(),
    }
}

fn tabbed() -> (World, Session) {
    let world = World::with(&[(1, ONE), (2, ONE), (3, THREE)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "one"), (3, "one")]);
    session.update_tabs(&[group(1, &[2])], &[WindowId(1), WindowId(2)]);
    (world, session)
}

#[test]
fn taking_a_tab_along_takes_its_whole_group_without_moving_anything() {
    let (_, mut session) = tabbed();
    let arrived = session.switch("two", &[WindowId(2)]);
    assert_eq!(arrived, vec![WindowId(1)], "the group, through its shown tab");
    assert_eq!(session.member(WindowId(2)).unwrap().workspace, "two");
    assert_eq!(session.member(WindowId(3)).unwrap().workspace, "one");
    assert_eq!(session.focus_after_switch(&arrived), vec![WindowId(1)]);
}

#[test]
fn a_group_hides_through_its_shown_tab_and_shares_its_pending_spots() {
    let (mut world, mut session) = tabbed();
    session.switch("two", &[]);
    carry_out(&mut session, &mut world);
    let spot = session.member(WindowId(1)).unwrap().pending[0];
    assert_eq!(session.member(WindowId(2)).unwrap().pending, vec![spot]);
    assert_eq!(
        world.frames[&WindowId(2)],
        ONE,
        "the hidden tab never moves itself"
    );
    let journaled: Vec<(u64, bool)> = session
        .journal()
        .iter()
        .map(|entry| (entry.window.0, entry.parked.is_some()))
        .collect();
    assert_eq!(
        journaled,
        vec![(1, true), (2, false), (3, true)],
        "the hidden tab only for its pending spots"
    );
}

#[test]
fn a_window_that_becomes_a_tab_brings_its_pending_spots_to_its_group() {
    let world = World::with(&[(1, ONE), (2, TWO)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "one")]);
    session.begin(WindowId(2), &Goal::Reconcile, Placement::Hide(OFF_LEFT), &[]);
    session.update_tabs(&[group(1, &[2])], &[WindowId(1), WindowId(2)]);
    for id in [1, 2] {
        assert_eq!(session.member(WindowId(id)).unwrap().pending, vec![OFF_LEFT]);
    }
}

#[test]
fn a_hide_spot_on_the_apps_other_windows_goes_once_each_is_seen_elsewhere_after_it_landed() {
    let mut world = World::with(&[(1, ONE), (2, TWO)]);
    let mut session = session_with(&world, &[(1, "two"), (2, "one")]);
    let spot = parking_origin(ParkingPolicy::CornerSliver, ONE, &[DISPLAY]).unwrap();
    session.begin(
        WindowId(1),
        &Goal::Reconcile,
        Placement::Hide(spot),
        &[WindowId(2)],
    );
    world.place(WindowId(1), spot, true);
    assert!(session.read_back(
        WindowId(1),
        Placement::Hide(spot),
        &world.facts(WindowId(1)),
        &[DISPLAY]
    ));
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[DISPLAY]);
    assert_eq!(
        session.member(WindowId(2)).unwrap().pending,
        vec![spot],
        "not known to have landed"
    );

    session.switch("two", &[]);
    assert_eq!(
        visit(&mut session, &mut world, 1, &Goal::Reconcile),
        (Placement::Show(ONE.origin()), true)
    );
    assert!(session.member(WindowId(1)).unwrap().pending.is_empty());
    assert_eq!(
        session.member(WindowId(2)).unwrap().pending,
        vec![spot],
        "not seen since it landed"
    );
    session.observe(WindowId(2), &world.facts(WindowId(2)), &[DISPLAY]);
    assert!(session.member(WindowId(2)).unwrap().pending.is_empty());
}

#[test]
fn a_spot_a_previous_run_journaled_stays_pending_after_a_hide_there_lands() {
    let mut world = two_windows();
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    let spot = parking_origin(ParkingPolicy::CornerSliver, TWO, &[DISPLAY]).unwrap();
    session.restore_pending(WindowId(2), &[spot]);
    carry_out(&mut session, &mut world);
    session.switch("two", &[]);
    carry_out(&mut session, &mut world);
    assert_eq!(world.frames[&WindowId(2)], TWO);
    assert_eq!(
        session.member(WindowId(2)).unwrap().pending,
        vec![spot],
        "a hide the previous run sent may still land"
    );
}

#[test]
fn a_hide_covers_the_other_windows_of_its_process_whose_group_isnt_known() {
    let world = World::with(&[(1, ONE), (2, ONE), (3, THREE)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "one"), (3, "one")]);
    session.begin(
        WindowId(1),
        &Goal::Reconcile,
        Placement::Hide(OFF_LEFT),
        &[WindowId(2)],
    );
    assert_eq!(session.member(WindowId(2)).unwrap().pending.len(), 1);
    assert!(
        session.member(WindowId(3)).unwrap().pending.is_empty(),
        "another app's window"
    );
}

#[test]
fn tabs_found_in_other_workspaces_join_their_shown_tab() {
    let world = World::with(&[(1, ONE), (2, ONE)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "two")]);
    let moved = session.update_tabs(&[group(1, &[2])], &[WindowId(1), WindowId(2)]);
    assert_eq!(moved, vec![WindowId(2)]);
    assert_eq!(session.member(WindowId(2)).unwrap().workspace, "one");
    assert_eq!(session.window_count("one"), 1);
}

#[test]
fn a_tab_group_is_never_focused_through_a_hidden_tab() {
    let (_, mut session) = tabbed();
    session.note_focus(WindowId(2));
    session.note_focus(WindowId(3));
    assert_eq!(session.focus_after_send(), vec![WindowId(3), WindowId(1)]);
}

// MARK: Focus and journal

#[test]
fn focus_after_a_switch_prefers_windows_taken_along_then_the_last_focused() {
    let mut world = World::with(&[(1, ONE), (2, TWO), (3, THREE)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "two"), (3, "two")]);
    session.note_focus(WindowId(3));
    carry_out(&mut session, &mut world);
    session.switch("two", &[]);
    carry_out(&mut session, &mut world);
    assert_eq!(session.focus_after_switch(&[]), vec![WindowId(3), WindowId(2)]);
}

#[test]
fn focus_after_a_send_goes_to_the_most_recently_focused_window_left() {
    let world = World::with(&[(1, ONE), (2, TWO), (3, THREE)]);
    let mut session = session_with(&world, &[(1, "one"), (2, "one"), (3, "one")]);
    session.note_focus(WindowId(2));
    session.note_focus(WindowId(1));
    session.begin(
        WindowId(1),
        &Goal::Send("two".into()),
        Placement::Hide(OFF_LEFT),
        &[],
    );
    assert_eq!(session.focus_after_send(), vec![WindowId(2), WindowId(3)]);
}

#[test]
fn the_journal_ahead_of_a_hide_already_lists_its_spot() {
    let world = two_windows();
    let session = session_with(&world, &[(1, "one")]);
    let spot = OFF_LEFT;
    let journal = session.journal_after(WindowId(1), |next| {
        next.begin(WindowId(1), &Goal::Reconcile, Placement::Hide(spot), &[]);
    });
    assert_eq!(journal.len(), 1);
    assert_eq!(journal[0].pending, vec![spot]);
    assert!(session.journal().is_empty(), "the session itself is unchanged");
}

#[test]
fn pending_spots_given_back_after_a_restart_reach_the_whole_group() {
    let (_, mut session) = tabbed();
    session.restore_pending(WindowId(2), &[OFF_LEFT]);
    assert_eq!(session.member(WindowId(1)).unwrap().pending.len(), 1);
}

fn journal_spots(session: &Session, id: u64) -> (Option<Point>, Vec<Point>) {
    session
        .journal()
        .into_iter()
        .find(|entry| entry.window == WindowId(id))
        .map(|entry| (entry.parked, entry.pending))
        .unwrap_or_default()
}
