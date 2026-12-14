//! Live scenarios. Each opens its own fixture windows, acts through real input, and checks
//! where the windows really ended up.

mod caps_lock;
mod clicks;
mod focus;
mod moves;
mod selection;
mod send_to_back;
mod shell;
mod snappy_key;
mod support;
mod swaps;
mod tabs;
mod uninstall;
mod unresponsive_apps;
mod workspaces;

use snappy_core::keys::Os;

use caps_lock::caps_lock_as_snappy_key;
use clicks::clicking_a_zoned_window_raises_only_it;
use focus::{focus_directions, focus_zones};
use moves::{
    arrow_shortcut, drag_snaps, full_screen_refused, grid_snap, minimum_size, nearest_empty_zone,
    zone_shortcut,
};
use selection::{
    place_selection, select_along_by_number, select_two_along_by_step, select_without_workspaces, unselect,
};
use send_to_back::{
    caps_lock_send_to_back, click_while_holding, put_back_floating, put_back_snappy_key_first,
    put_back_stack, send_to_back_beside_wide, send_to_back_floating, send_to_back_stack,
    send_to_back_two_apps,
};
use shell::{app_window_activates_once_shown, menu_bar_item, menu_bar_menu_opens, overlay_floats};
use snappy_key::chosen_snappy_key;
pub use snappy_key::{free_snappy_key, with_free_snappy_key};
pub use support::{Context, TITLE_BAR_GRIP};
use swaps::{
    floating_keyboard_swap, floating_swap, floating_swap_fallback, inverted_drag, keyboard_swap, swap_drag,
};
use tabs::{tabs_along, tabs_beside_another_desktop};
use uninstall::{uninstalling_after_a_crash_returns_windows, uninstalling_quits_and_returns_windows};
use unresponsive_apps::{switching_past_an_app_that_isnt_responding, switching_while_an_app_is_starved};
use workspaces::{
    display_change_keeps_windows_parked, minimized_window_through_switches_and_quit, quit_returns_windows,
    restart_keeps_workspaces, send_and_stay_batch, send_and_switch, send_to_workspace, step_workspaces,
    workspace_switch,
};

/// The platform the scenarios run on, for names and the chords it keeps.
pub const PLATFORM: Os = if cfg!(target_os = "macos") {
    Os::MacOs
} else if cfg!(windows) {
    Os::Windows
} else {
    Os::Linux
};

/// What a passing scenario measured.
#[derive(Debug, Default)]
pub struct Outcome {
    pub elapsed_ms: Option<f64>,
    pub note: Option<String>,
    /// Why the scenario can't apply here, when it can't.
    pub skipped: Option<String>,
}

impl Outcome {
    pub fn skipped(reason: &str) -> Outcome {
        Outcome {
            skipped: Some(reason.to_owned()),
            ..Outcome::default()
        }
    }
}

pub type Scenario = fn(&mut Context) -> Result<Outcome, String>;

pub const ALL: &[(&str, Scenario)] = &[
    ("shift_drag_snaps_to_the_zone", drag_snaps),
    ("zone_shortcut_moves_the_focused_window", zone_shortcut),
    ("arrow_shortcut_moves_to_the_next_zone", arrow_shortcut),
    ("zone_shortcut_into_an_occupied_zone_swaps", keyboard_swap),
    ("dropping_on_an_occupied_zone_swaps", swap_drag),
    ("the_swap_key_stacks_instead_of_swapping", inverted_drag),
    ("grid_sized_windows_snap_without_waiting", grid_snap),
    ("minimum_sizes_are_respected", minimum_size),
    (
        "a_floating_window_sends_the_occupant_to_the_zone_under_it",
        floating_swap,
    ),
    (
        "a_floating_window_moved_by_keyboard_sends_the_occupant_to_the_zone_under_it",
        floating_keyboard_swap,
    ),
    (
        "a_floating_window_over_the_destination_swaps_into_its_frame",
        floating_swap_fallback,
    ),
    (
        "the_nearest_empty_zone_shortcut_skips_the_occupied_zone",
        nearest_empty_zone,
    ),
    (
        "overlays_float_above_windows_without_taking_focus",
        overlay_floats,
    ),
    ("the_menu_bar_item_is_shown", menu_bar_item),
    ("the_menu_bar_item_opens_its_menu_every_time", menu_bar_menu_opens),
    (
        "opening_snappy_again_makes_it_active_only_once_its_window_shows",
        app_window_activates_once_shown,
    ),
    (
        "switching_workspaces_by_number_parks_and_returns_windows",
        workspace_switch,
    ),
    ("previous_and_next_shortcuts_cycle_workspaces", step_workspaces),
    ("sending_parks_the_window_in_its_new_workspace", send_to_workspace),
    ("send_and_switch_follows_the_window", send_and_switch),
    (
        "sending_to_the_next_workspace_three_times_sends_three_windows_and_stays",
        send_and_stay_batch,
    ),
    (
        "a_selected_window_goes_along_to_the_workspace_switched_to_by_number",
        select_along_by_number,
    ),
    (
        "two_selected_windows_go_along_to_the_next_workspace",
        select_two_along_by_step,
    ),
    ("selecting_a_selected_window_again_unselects_it", unselect),
    (
        "a_tabbed_window_taken_along_keeps_every_tab_there_once_they_are_dragged_out",
        tabs_along,
    ),
    (
        "a_window_left_on_another_desktop_never_joins_the_tab_group_opened_in_its_place",
        tabs_beside_another_desktop,
    ),
    ("focus_shortcuts_move_focus_between_windows", focus_directions),
    (
        "focus_shortcuts_move_between_zoned_windows_past_a_floating_one",
        focus_zones,
    ),
    (
        "clicking_a_zoned_window_raises_only_it",
        clicking_a_zoned_window_raises_only_it,
    ),
    (
        "pressing_send_to_back_sends_the_window_in_front_behind_the_others",
        send_to_back_stack,
    ),
    (
        "pressing_send_to_back_sends_the_window_in_front_behind_another_apps_windows_in_order",
        send_to_back_two_apps,
    ),
    (
        "pressing_send_to_back_leaves_a_window_in_front_of_a_covered_one_in_front_of_it",
        send_to_back_beside_wide,
    ),
    (
        "pressing_send_to_back_twice_from_a_floating_window_moves_only_the_window_sent_back",
        send_to_back_floating,
    ),
    (
        "holding_send_to_back_shows_whats_behind_and_letting_go_puts_it_back",
        put_back_stack,
    ),
    (
        "holding_send_to_back_on_a_floating_window_puts_the_stack_back_exactly",
        put_back_floating,
    ),
    (
        "holding_send_to_back_and_letting_go_of_the_snappy_key_first_still_puts_it_back",
        put_back_snappy_key_first,
    ),
    (
        "clicking_while_holding_send_to_back_leaves_the_window_at_the_back",
        click_while_holding,
    ),
    (
        "space_places_two_selected_floating_windows_into_empty_zones",
        place_selection,
    ),
    (
        "selecting_works_with_workspaces_off_and_clearing_removes_the_outlines",
        select_without_workspaces,
    ),
    (
        "a_chosen_snappy_key_moves_windows_with_its_own_modifiers",
        chosen_snappy_key,
    ),
    (
        "caps_lock_held_is_the_snappy_key_and_tapped_alone_toggles_caps_lock",
        caps_lock_as_snappy_key,
    ),
    (
        "caps_lock_and_b_press_and_hold_as_send_to_back_does",
        caps_lock_send_to_back,
    ),
    (
        "restarting_keeps_every_window_in_its_workspace_and_quitting_still_returns_them",
        restart_keeps_workspaces,
    ),
    (
        "a_window_parked_while_the_display_changes_size_stays_parked_without_a_warning",
        display_change_keeps_windows_parked,
    ),
    ("quitting_returns_parked_windows", quit_returns_windows),
    (
        "a_minimized_window_stays_minimized_through_switches_and_comes_back_after_quitting",
        minimized_window_through_switches_and_quit,
    ),
    (
        "switching_past_an_app_that_isnt_responding_moves_the_rest",
        switching_past_an_app_that_isnt_responding,
    ),
    (
        "switching_while_an_app_is_starved_stays_responsive",
        switching_while_an_app_is_starved,
    ),
    ("full_screen_windows_are_never_moved", full_screen_refused),
    // Last, since on GNOME they remove the extension the others need.
    (
        "uninstalling_quits_snappy_brings_back_hidden_windows_and_deletes_its_files",
        uninstalling_quits_and_returns_windows,
    ),
    (
        "uninstalling_after_a_crash_brings_back_hidden_windows",
        uninstalling_after_a_crash_returns_windows,
    ),
];
