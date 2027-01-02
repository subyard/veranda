# Veranda GTK desktop

This Linux application links gtk4-rs, libadwaita and the native Rust client in one process.
A navigator lists this computer and the saved servers with their yards; the content shows the
selected host or yard. [The design](../docs/tasks/design/window.md) and [how the window is
built](../docs/tasks/design/window-architecture.md) describe it. Up to 900 pixels the sections
move to the bottom, up to 640 pixels the window shows the navigator or the content.

The selection is kept in the client's private store. A saved selection that is gone falls back to
the current yard of this computer. Saved servers load in the background, a few at a time, and each is tried
once at the start. `Hosts and yards` shows all hosts on one page. Ctrl+K searches hosts, yards, sections and the
settings of the open object, Alt+1 to Alt+5 open a section, and the main menu has the other shortcuts and the
choice of colours.

`Show advanced details` in the main menu is off at first and is remembered. It adds setting names, identifiers,
sources, error codes, the texts of Subyard as they are, plan digests and the command of a terminal. Without it a
text of Subyard is told in the words of [`wording.rs`](src/wording.rs). One that is not known there is
shown word for word as `Subyard says: “…”`.

`Connect a server` opens a page in the window. Enter a host or `user@host`, optionally `:port`
(brackets for IPv6), and review the public SSH fingerprint and the consequences. Accepting it
precedes SSH agent authentication, product, RPC and capability negotiation, the discovery of the
host and its registration. A changed key of a saved server hides its yards until the user reviews
the new key with `Review server key…`. A failed check, a changed identity of the host or stale
metadata cannot replace a registration. The desktop never reads or writes registrations of the
CLI. It asks for a password or a secret only for a plan that the user has confirmed.

`Remove server…` deletes the selected server's saved connection, drafts and pinned position.

A row of the navigator tells its state in its tooltip and accessible description. Overview
turns what the host reports into checks: a line for each fact, with its problems and the time of
the check. A problem has a button when the host names a repair that Veranda knows. "Still to do" on top
keeps what an operation left to the user: to restart the computer, to log in again or to connect again. A row
goes when Veranda sees that it is done. Only where nothing tells that, as for the restart of a server, it has
`Done`.

## Owner pages and operation review

The sections of a host are Overview, Settings, Repository, Keys and secrets, and Network; those of a yard
are Overview, Apps, Settings and Environments. Network is there while the host has several yards or something
to say about their network. Overview has the checks, the yards with Start and Stop, the projects
with buttons for VS Code and a terminal, and the technical details. `More actions` has Apply
settings, a terminal, its command with advanced details, and the monitor of the host. They use native typed session
descriptors; a missing htop returns an error of the host, and its terminal remains available.
Start, Stop, Apply settings and the creation of a yard from a preset prepare plans of the host.
Creation targets a connected host; selecting an unknown yard never creates it.

Apps shows the first problem and the available action for each app, with checks below.
Only services in the yard have a switch. VS Code opens from a project on Overview.
A repair uses the same checked action as Overview. Coding tools have their own switches.
Reopening Apps reads the yard again. Check again also repeats local detection. Refreshes keep
the rows and expanded checks. A host without the resource list keeps app profiles under Environments.
Save report writes the visible checks to a file.
Connecting this computer to Herdr or Orca is still pending.

Settings lists the changed values first and finds the others by name, description or value. A row opens a
dialog with the levels that the value comes from, the winning one on top, and an editor that fits its type.
`Review change` prepares one plan that saves the value for this yard or this host; Reset removes it there.
What the host keeps to itself, paths and executables are read-only, and so is a setting whose type, kind,
application or level Veranda does not know.

Environments turns the toolchains of a yard on and off together with one plan, which takes effect after
Apply settings. The state is what the host found in the running yard; `Set up…` is a plan of its
own. If the host offers `ENVIRONMENT_PROFILES_ADD` and `ENVIRONMENT_PROFILES_REMOVE`, the plan changes only
the switched environments and saves no full list. The page names the choices for this host or all hosts that a
saved full list hides, and says why nothing can be switched where the host leaves out what is needed for it.
The rules are in [`profiles.rs`](src/profiles.rs).

An environment that needs a connection, such as GitHub, has a part of its own there: `Connect GitHub…` opens the
form that the host describes, and the secret is asked for after the plan. `Use GitHub for Git in this yard` then
leads through the remaining plans, and turns it off again. `Add project…` leads to
this part while the host shows no connection.

What the user writes is kept as a draft for this yard or host until the host has it, across refreshes and
restarts. Writing the value in force again ends it. Future enum values display as unknown; unknown object members are
ignored. What a host does not offer because of its version says which side needs an update, as
[Functions and versions](../docs/development.md#functions-and-versions) describes.

Repository tells how the settings that the host keeps in Git stand to the shared ones, and lists the changes
with their settings. `Connect…` takes an SSH or HTTPS address without a password; an address that could hold
one is neither saved as a draft nor sent. `Receive` and `Save` are plans of the host. Nothing asks the Git
server by itself: only `Refresh` on this page does, on a thread of its own, and the host keeps nothing of that
look. Its answer counts until something changes on the host.

`Shared settings` in the navigator, from two hosts on, shows the settings that can be shared on all hosts side by
side, one setting with its hosts and yards, and the hosts that follow the shared ones. Its hosts are read when
the page opens, on Refresh and after an operation. Each button of a row prepares a plan of that one host. The dialog
of such a setting asks whether to save only on this host or on all hosts that share these settings. The
[design](../docs/tasks/design/shared-settings.md) has the states and the rules.

Keys and secrets shows this connection, the servers that the host knows, the hosts that it exchanges secrets
with and the fingerprints of their keys, and the secrets by name. `Sync now` is a plan. `Add secret…` and `Replace…`
first show in a plan who can read the value and then ask for it, in a hidden field or from a file. It is sent once and
shown nowhere. After a file was stored, Veranda offers to delete it, and deletes it only if it is still the same file.
Some secrets, such as the key of GitHub, are used on the host from a file, and a replacement leaves that file as it was.
`Put in use…`, after the replacement and at any time in the list, is the plan that hands the stored value over. The host
does not tell whether that was done, so Veranda offers it always and says only that the secret is stored.
An unknown policy or state turns the actions off and says why. Network shows how the yards are kept apart and
the exceptions; it is changed with Subyard on the host.

A plan opens in a dialog with its three facts (can be undone, what it changes or interrupts, administrator password),
the consequences as the host reports them, and the exact steps under Details. The confirming button
is named by the action, for example "Stop yard", and never takes focus by itself. A plan with an
unknown target can still be confirmed because the confirmation choice comes from the closed
`confirmation` field. The plan works once. Closing the dialog or Discard releases it, and after its
time is over the same plan can be asked for again. The dialog opens only if focus did not move since
the plan was requested; otherwise the bar at the bottom of the window offers Review.

`Add project…` copies a project from a Git address into the yard. An address with a user name and a password is
refused and taken out of the field at once, without undo, and nothing that was typed is saved as a draft. If the
yard has a project with the name of the address, a free name is written into the field and can be changed. The
bin in the row of a project removes it. `More actions` of a yard has `Clean up…` and `Remove yard…`; that of a
host has `Update Subyard…` and `Finish update…`. Before a project or a yard goes, the plan names what is lost
with it. The details of a failure list its causes, each with at most one button that comes from the host.

A plan can take most of a minute. The bar says so, and Cancel ends the wait at once.

The password dialog lists the steps that need administrator rights and has one hidden field. A wrong answer on
this computer opens it again with an empty field; for a server the password is sent once, and only `Review again`
starts another try. If rights are needed that nobody can be asked for, the plan cannot be confirmed.

The bar stays while the user moves between objects. It shows one operation and, on a line of its own,
the outcomes that are unknown. Cancellation waits for the outcome that the host reports. Connection
loss or interrupted execution remains Unknown, never success. A rejection before admission is typed
as Not submitted and releases its interrupted-intent record; admitted work with transport loss
remains Unknown. Review plans and trust capabilities are never persisted or reused after restart.

Scoped nonsecret drafts and interrupted operation identifiers use a separate
bounded private `desktop.json`, keyed by connection, owner host ID and yard ID; a yard whose owner
sends no ID is keyed by its name. State in an older format is discarded. Native permission/ACL checks, atomic replacement
and a stale baseline prevent concurrent overwrite. Storage failure disables new
mutations until reopen. Each unknown outcome stays in the bar
until the user dismisses it; dismissing never retries, and a retry needs an
authoritative refresh and a fresh plan. At 32 unknown outcomes one must be dismissed
before another operation starts. Draft text uses GTK text widgets, including
multiline and Unicode values, and survives other sections and objects, Refresh and restart.
A read in the background keeps every row, editor and buffer, and updates texts and buttons in place.
Reads, preparation, execution, cancellation, launch and draft writes run off GTK;
pending read/detail/state requests coalesce and owner commands have bounded admission.

## Build and focused checks

Use current stable Rust selected by [`rust-toolchain.toml`](../rust-toolchain.toml),
`pkg-config`, and system GTK4 and libadwaita development files
(`libgtk-4-dev` and `libadwaita-1-dev` on Debian/Ubuntu). Its icons need `librsvg2-common` and
`adwaita-icon-theme`, also for the window checks below. The desktop needs GTK 4.10
and libadwaita 1.5 or newer; Ubuntu 24.04 has 4.14 and 1.5. libadwaita asks the desktop portal for
the colour scheme at the start; a portal that does not answer delays the window by up to 25 seconds.
Build output stays outside the source directory:

```sh
CARGO_TARGET_DIR=.build/veranda-desktop cargo test --manifest-path desktop/Cargo.toml --locked
CARGO_TARGET_DIR=.build/veranda-desktop cargo build --manifest-path desktop/Cargo.toml --locked
```

Default tests run without a display. The window, navigator and
latency measurement checks are explicitly ignored there and run separately on Linux with `xvfb`
and `xauth` installed:

```sh
fixture_root="$(mktemp -d /tmp/veranda-gtk-widgets.XXXXXX)"
chmod 0700 "$fixture_root"
trap 'rm -rf -- "$fixture_root"' EXIT
install -d -m 0700 "$fixture_root/runtime"
GDK_BACKEND=x11 GSK_RENDERER=cairo TMPDIR="$fixture_root" \
  XDG_RUNTIME_DIR="$fixture_root/runtime" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
  cargo test --manifest-path desktop/Cargo.toml --locked --bin veranda \
  window::navigator::tests::rebuilt_selection_is_visible_without_stealing_or_stale_callbacks \
  -- --ignored --exact --test-threads=1
GDK_BACKEND=x11 GSK_RENDERER=cairo TMPDIR="$fixture_root" \
  XDG_RUNTIME_DIR="$fixture_root/runtime" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
  cargo test --manifest-path desktop/Cargo.toml --locked --bin veranda \
  window::popup::tests::a_dialog_closes_once_on_whatever_frame_and_by_whomever \
  -- --ignored --exact --test-threads=1
GDK_BACKEND=x11 GSK_RENDERER=cairo TMPDIR="$fixture_root" \
  XDG_RUNTIME_DIR="$fixture_root/runtime" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
  cargo test --manifest-path measurement/Cargo.toml --locked \
  tests::a_latency_ends_at_the_painted_frame_of_the_real_window \
  -- --ignored --exact --test-threads=1
checks="$(cargo test --manifest-path desktop/Cargo.toml --locked --bin veranda --no-run --message-format=json |
  python3 -c 'import json, sys; print([v["executable"] for v in map(json.loads, sys.stdin) if v.get("executable")][-1])')"
# The helper for the administrator password works only where no other account can change it.
helper="$(cargo build --manifest-path desktop/Cargo.toml --locked --bin veranda-askpass --message-format=json |
  python3 -c 'import json, sys; print([v["executable"] for v in map(json.loads, sys.stdin) if v.get("executable")][-1])')"
install -d -m 0700 "$fixture_root/bin"
install -m 0755 "$checks" "$helper" "$fixture_root/bin"
checks="$fixture_root/bin/$(basename "$checks")"
for check in \
  refreshes_and_selection_keep_rows_buttons_focus_and_scroll \
  a_refresh_without_changes_keeps_every_widget_and_reads_details_once \
  a_yard_that_is_read_with_commands_becomes_current_and_its_stop_outside_is_noticed \
  a_plan_opens_only_if_the_user_stayed_and_never_focuses_the_confirming_button \
  a_plan_ends_with_its_time_and_can_be_asked_for_again \
  an_answer_counts_only_for_the_inventory_it_was_asked_with \
  a_late_press_sends_nothing_from_a_page_that_was_replaced \
  a_draft_outlives_its_dialog_refreshes_and_other_yards_and_ends_when_it_is_dropped \
  settings_are_filtered_searched_reset_and_only_changed_where_veranda_knows_them \
  environments_are_turned_on_together_and_set_up_one_by_one \
  every_page_and_dialog_fits_the_narrowest_window \
  the_sections_stay_whole_below_every_message_of_a_narrow_window \
  a_project_comes_from_a_git_address_that_is_kept_nowhere \
  what_is_lost_with_a_project_or_a_yard_is_named_before_it_goes \
  only_the_project_that_was_chosen_is_removed \
  a_password_removes_only_the_chosen_project_of_a_server \
  a_host_that_reads_long_holds_up_no_other_host \
  the_menus_offer_what_the_host_can_plan \
  a_failure_and_a_problem_have_one_button_from_the_host \
  what_is_left_to_do_stays_until_it_is_done \
  a_result_is_what_the_host_shows_after_it \
  an_update_says_the_version_that_is_there_afterwards \
  an_interrupted_update_is_finished_from_the_page_of_its_host \
  a_taken_name_gets_a_free_one_that_can_be_changed \
  a_password_in_an_address_is_taken_out_of_the_window \
  long_names_of_a_host_are_cut_only_for_the_eye \
  a_page_is_read_while_a_plan_is_made \
  a_dialog_that_serves_every_host_never_mixes_what_was_written_for_them \
  a_dialog_says_that_its_host_is_read_only_while_it_is \
  a_cancelled_connection_leads_back_to_where_it_was_opened \
  a_review_opens_its_object_from_the_page_of_all_hosts \
  a_server_without_a_session_says_when_it_was_seen \
  a_server_whose_session_made_room_for_another_is_not_called_connected \
  a_plan_offers_to_try_again_only_when_an_answer_is_missing \
  a_dialog_has_the_height_that_its_width_and_its_note_need \
  a_look_at_the_git_server_happens_only_when_asked_and_counts_until_something_changes \
  a_repository_is_connected_by_an_address_and_nothing_else_is_kept_of_it \
  apps_of_a_yard_stay_in_environments_without_a_resource_list \
  apps_of_a_yard_keep_focus_checks_and_read_again_on_return \
  apps_of_a_yard_follow_creation_after_enter_password \
  apps_of_a_yard_do_not_confirm_a_repair_just_because_the_service_is_up \
  apps_of_a_yard_refresh_a_denied_start_after_the_last_attempt \
  apps_of_a_yard_stop_showing_a_read_after_the_host_fails \
  apps_of_a_yard_finish_turning_off_even_if_inventory_fails \
  apps_of_a_yard_finish_changing_even_if_inventory_fails \
  apps_of_a_yard_label_earlier_results_in_the_saved_report \
  apps_of_a_yard_start_before_one_app \
  apps_of_a_yard_name_skipped_apps \
  apps_of_a_yard_explain_unreadable_apps \
  apps_of_a_yard_keep_choices_after_refreshing_creation \
  apps_of_a_yard_keep_choices_after_a_refused_plan \
  apps_of_a_yard_keep_choices_after_dismissing_creation \
  apps_of_a_yard_renew_between_on_and_off \
  apps_of_a_yard_resume_checks_after_dismiss \
  apps_of_a_yard_hold_their_places_during_refresh \
  apps_of_a_yard_place_actions_and_details_in_the_wide_rows \
  apps_of_a_yard_keep_button_focus_across_the_breakpoint \
  apps_of_a_yard_stay_in_place_while_starting \
  apps_of_a_yard_keep_choices_when_another_plan_replaces_creation \
  apps_of_a_yard_wait_for_a_fresh_list_after_dismissal \
  apps_of_a_yard_keep_choices_in_an_unknown_yard_state \
  apps_of_a_yard_are_not_offered_at_creation_without_the_function \
  apps_of_a_yard_verify_a_switch_once_after_leaving \
  apps_of_a_yard_follow_the_service_and_review_the_loss \
  apps_of_a_yard_are_reviewed_separately_after_creation \
  apps_of_a_yard_never_open_after_leaving_creation \
  a_new_yard_has_a_free_name_and_a_choice_that_the_host_still_offers \
  saved_servers_are_read_in_the_background_and_what_is_open_stays \
  keys_and_network_say_what_the_host_knows_and_an_empty_network_has_no_page \
  a_server_is_connected_in_steps_and_its_key_is_read_before_anything_is_pressed \
  a_host_that_fails_says_why_in_place_of_its_sections_and_an_open_yard_stays \
  all_hosts_are_on_one_page_and_the_last_object_waits_behind_it \
  the_search_opens_places_and_starts_nothing \
  chosen_colours_are_kept \
  raw_names_and_codes_stand_beside_the_words_only_with_advanced_details \
  a_planning_can_be_cancelled_and_the_next_one_follows_at_once \
  storage_that_fails_closes_the_editors_and_gives_every_refused_press_its_reason \
  review_again_asks_for_the_same_yard_at_the_press_and_never_later \
  a_plan_without_anything_to_weigh_shows_no_warning_and_keeps_the_focus \
  a_confirmed_plan_that_was_not_started_stays_under_review_when_its_dialog_is_gone \
  an_unknown_outcome_is_looked_up_where_it_belongs \
  a_page_does_not_wait_for_its_slow_checks \
  an_answer_on_its_way_concludes_nothing_and_ends_on_any_yard \
  every_icon_is_drawn_and_known_to_the_check_of_the_package \
  veranda_update_waits_for_a_choice_and_remembers_it \
  an_update_outside_the_window_reconnects_once_and_repeats_no_plan \
  an_older_or_newer_subyard_keeps_the_page_and_names_the_side_to_update \
  a_finished_operation_is_read_without_live_updates_and_the_open_yard \
  cancellation_depends_on_the_session_that_runs_the_operation \
  a_review_ends_with_its_renewed_or_lost_session \
  rows_and_plans_follow_the_yard_and_not_its_name \
  closing_during_an_operation_asks_and_records_the_real_outcome \
  unknown_outcomes_wait_for_dismissal_and_a_removed_remote_is_forgotten \
  a_folded_window_keeps_the_object_and_the_keyboard_stays_on_the_page \
  a_hidden_character_of_a_host_is_a_sign_wherever_it_is_drawn \
  a_draft_is_drawn_with_signs_and_sent_as_it_is_and_the_next_setting_is_looked_at_anew \
  a_draft_belongs_to_one_object_and_can_be_discarded_without_an_editor \
  sharing::a_save_for_all_that_is_reviewed_again_is_compared_with_its_dialog \
  sharing::a_review_again_gives_way_to_another_dialog \
  sharing::an_unknown_end_of_a_save_says_what_waits_on_its_host \
  sharing::the_place_to_save_decides_anew_whether_there_is_something_to_save \
  sharing::a_review_reads_its_own_host_again \
  sharing::hosts_stand_side_by_side_and_a_row_asks_its_own_host \
  sharing::a_host_that_is_off_keeps_its_last_value_and_is_read_when_it_answers \
  sharing::a_setting_is_saved_for_all_hosts_and_a_save_that_was_not_sent_leads_to_its_page \
  sharing::a_shared_value_is_removed_after_the_page_said_what_each_host_has_then \
  sharing::a_host_that_differs_takes_the_shared_version_from_both_pages \
  sharing::a_receive_that_brings_nothing_is_an_answer_and_no_question \
  sharing::hosts_without_a_repository_are_led_to_connect_one \
  sharing::a_row_leads_to_the_setting_on_its_host \
  sharing::a_host_that_is_slow_holds_up_no_other \
  sharing::many_hosts_and_settings_fit_and_stay_quick \
  sharing::a_save_for_all_with_a_password_is_compared_before_and_read_after \
  sharing::a_shared_change_goes_on_with_a_password_that_nobody_announced \
  sharing::a_save_that_is_compared_before_the_next_frame_opens_its_review \
  sharing::this_computer_asks_during_a_save_for_all_and_is_read_after_it \
  text_of_a_host_is_never_markup \
  this_computer_asks_over_whatever_is_shown_until_an_answer_is_right \
  an_operation_ends_with_its_password_dialog_and_says_why \
  a_server_gets_its_password_once_after_the_confirmation \
  a_server_that_did_not_say_it_needs_a_password_can_still_get_one \
  a_plan_that_cannot_get_the_password_is_not_confirmed \
  a_window_that_closes_around_a_password_dialog_leaves_no_wrong_note \
  the_hidden_field_shows_as_many_characters_as_are_sent \
  both_messages_of_the_bar_are_complete_or_scroll \
  a_long_question_of_the_computer_leaves_the_field_and_the_buttons_on_the_screen \
  the_password_dialog_fits_the_narrowest_window \
  a_secret_is_named_reviewed_and_then_entered_once \
  a_replaced_secret_is_put_in_use_with_a_plan_of_its_own \
  a_value_from_a_file_is_sent_as_it_is_and_the_file_can_go \
  a_file_that_took_the_name_of_the_sent_one_is_not_deleted \
  a_form_that_the_host_changes_keeps_no_value_under_another_name \
  a_project_offers_the_github_connection_only_while_the_host_shows_none \
  a_value_whose_answer_is_lost_stays_unconfirmed \
  github_is_connected_and_then_used_for_git_with_one_switch \
  the_dialogs_for_a_secret_fit_the_narrowest_window; do
  GDK_BACKEND=x11 GSK_RENDERER=cairo TMPDIR="$fixture_root" HOME="$fixture_root" \
    XDG_RUNTIME_DIR="$fixture_root/runtime" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
    "$checks" "window_tests::$check" --ignored --exact --test-threads=1
done
```

The window checks open the real window with a synthetic owner and tools in their own
directory. Each runs in its own process. Built with `--features measurement`, the same program has
two more: `a_refresh_is_measured_to_its_own_answer` and
`nothing_is_measured_for_a_view_that_was_hidden_or_replaced`.

This private display and Cairo renderer belong only to the widget check; resource
measurements use their own renderer and lifecycle policy. CI runs both the default
headless tests and these explicit widget checks, and `dev/check-display-tests.py` fails for one that is
missing in its list. libadwaita 1.5 of Ubuntu 24.04 measures the bars at the bottom without their width;
[`bottom.rs`](src/window/bottom.rs) gives them the right height.

## Measurement build

The shipped desktop has no measurement code: memory, CPU and start time are measured from outside.
Latencies inside the application need a build with the feature `measurement`, which links the
crate [`measurement/`](../measurement/). `src/probe.rs` is the only place that calls it.

```sh
CARGO_TARGET_DIR=.build/veranda-desktop cargo build --manifest-path desktop/Cargo.toml --locked --features measurement
install -d -m 0700 .build/latencies
SUBYARD_VERANDA_TRACE="$PWD/.build/latencies/run.json" .build/veranda-desktop/debug/veranda
```

The variable names a new file by its absolute path; an existing one is never replaced. The
application writes it with mode `0600` after its window has closed. If that fails, it prints
`Veranda trace: UNKNOWN` and keeps its exit status. The file holds the renderer, the display
backend, each latency in microseconds and the number of unknown starts per kind, and no names,
paths or addresses. A latency ends at the first frame painted after the widgets show the result;
the compositor may present that frame later.

| Kind | Starts when | The frame shows |
| --- | --- | --- |
| `selection` | the user selects another row | the selected host or yard, from the inventory already loaded |
| `local_request` | the user or the window asks for a read of the local owner | the inventory of that read |
| `owner_event` | the worker receives an owner event from the client | the next current inventory of that owner |
| `reconnect` | the client starts to connect again, not when the network returns | the first current inventory after it |

Only the selected owner is on screen, so events and reconnects of other owners are unknown. So is
every start that fails, repeats one that still waits, has no frame when the application ends, or
whose view is replaced or covered by the connection form before the frame. A refresh ends only with
its own answer, not with an automatic read, and is unknown if a later refresh replaces it.

The selection/error model and worker can also compile without GTK development files:

```sh
CARGO_TARGET_DIR=.build/veranda-desktop cargo test --manifest-path desktop/Cargo.toml --locked --no-default-features
```

For a development launch, put a released engine from the
[engine lock](../docs/development.md#contract-and-engines) on PATH:

```sh
engine="$(python3 dev/fetch-engines.py | tail -n 1)"
PATH="$(dirname "${engine#*=}"):$PATH" .build/veranda-desktop/debug/veranda
```

A GUI admits an engine by [engine admission](../docs/development.md#engine-admission): protocol
range, required capabilities and the minimum contract revision. The page of a host with another
engine only says which side needs the update; the shell does not parse CLI output or provide a compatibility bypass. App data
uses `$XDG_DATA_HOME/subyard/veranda`, falling back to
`$HOME/.local/share/subyard/veranda`.

## Disposable X11 and Wayland SHORT

`wayland-short.py GUI_ELF ENGINE_ELF` runs only as an unprivileged user on a disposable
machine: a GitHub-hosted runner (`GITHUB_ACTIONS=true` and `RUNNER_ENVIRONMENT=github-hosted`)
or an allocated Subyard E2E VM (`SUBYARD_E2E_VM=1`). `ENGINE_ELF` is `bin/yard-engine` of a
released runtime that `dev/fetch-engines.py --release VERSION DIR` staged with its release
assets; the GUI starts that runtime's `bin/yard`. It reuses typed owner-inventory,
process-identity and cleanup helpers. It installs its dependencies, prepares
20 configured **NOT_CREATED** yards with 200 actual project records, then runs a
same-build GUI lifetime. X11 is the primary operating scenario: add `--x11` for a
private Xvfb display with Openbox and XTEST input through `xdotool`. The existing
default runs Wayland on labwc headless/Pixman with `wtype`; both backends require
their own native result. AT-SPI only reads accessibility. Physical Refresh,
the sections and close are checked. A new inventory
observation and ten visible project names are checked before natural GUI close,
observed child death and fixture cleanup. Configured records do not establish
container start/provision lifecycle. A captured screenshot is separate from any
latency or resource measurement.
The X11 driver verifies that the one visible window with the title of the application belongs to the exact owned
GUI PID before activation and each key or text event, and verifies the active
window again after activation. It does not use
accessibility actions or synthetic window-directed key events. Both X11 and Wayland support `--remote` and `--remote --ui`;
text uses their native keyboard injection tools. Each result identifies its backend, screenshot, original
GUI exit and observed process identities.
Add `--latencies` for a GUI from the [measurement build](#measurement-build). Each GUI lifetime
gets its own new output file; drivers, services and SSH fixtures do not see the variable. After
the natural close the helper checks the file and reports count, p95 and maximum per kind. A
missing, unsafe, malformed or empty file fails the run. These are functional runs, not latency
acceptance. `--ime` and `--environments-diagnostic` have nothing to measure and refuse the option.

Text is typed only while the one focused, editable entry has the expected name, such as `Server address`.
Places are opened through the search. The refresh check keeps the focus in `Search settings` and compares the
same entry's text, caret and selection before and after F5:
[GTK keyboard refocus can select all entry text](https://github.com/GNOME/gtk/blob/4.18.6/gtk/gtktext.c#L3229-L3249).

For a focused local diagnosis, use `wayland-short.py GUI ENGINE --x11
--environments-diagnostic` on a disposable machine.
This diagnostic runs one configured-fleet GTK lifetime through the same physical
Environments → Review change → Discard sequence as `--remote --ui`,
then closes naturally. It excludes SSH onboarding and restoration and establishes
no acceptance or timing result. Its local workload budget stays 90 seconds.
The existing full remote UI workload and its 600-second per-lifetime budget are
unchanged. The input driver keeps at most 512 cached progress records on stdout
and atomically replaces one private checkpoint of at most 1024 bytes afterward.
The watchdog retains that last checkpoint before attempting a screenshot;
checkpoint, screenshot and primary timeout outcomes remain separate. Neither
progress writer performs accessibility queries or retains UI text or typed data.
X11 watchdog capture requires exactly one visible window of the owned GUI PID;
hidden auxiliary windows do not count toward that visible singleton.

[`dev/e2e/veranda-short.sh GUI ENGINE_VERSION [OPTIONS...]`](../dev/e2e/veranda-short.sh) is the
lane entrypoint. [`.github/workflows/e2e.yml`](../.github/workflows/e2e.yml) runs it on hosted
runners after [`dev/ci/prepare-runner.sh`](../dev/ci/prepare-runner.sh); see
[Physical lanes](../docs/development.md#physical-lanes). It refuses other machines, and changes
the host: never run it on a development machine. It stages the locked release assets of
`ENGINE_VERSION` from [`dev/engines.json`](../dev/engines.json), runs the release's Phase 1
installer `scripts/01-install-incus.sh`, which installs Incus and enrolls the operator, and then
starts the whole helper in a fresh session that holds the new group, with an independent copy
of the GUI, the staged engine and its own options. Running the helper directly can fail with
Incus socket permission denied. Platform preparation installs the staged runtime archive
under the disposable fixture state with the release installer
`subyard-install-runtime-release.sh`, which must equal the archive's own copy, and runs its
supported `migrate --yes` boundary before `init`. The installed engine must match the staged
engine bytes. The fixture removes its isolated runtime with the rest of its owned state.
The lanes are `x11` (`--x11`), `wayland` (no option), `x11-remote-ui` (`--x11 --remote --ui`)
and `wayland-ime` (`--ime`). `--remote` uses [`dev/e2e/loopback-sshd.sh`](../dev/e2e/loopback-sshd.sh).
Add `--remote` to run three same-build lifetimes against an isolated real loopback
SSH server and system SSH agent with synthetic keys on the disposable VM. This
checks first-key decline/accept, compatible owner discovery, cancellation during
an authenticated but blocked RPC negotiation, remote Refresh, saved host/yard/section
restoration, local selection restoration and a separate replacement-key Repair.
It checks private metadata and natural death of observed GUI/engine/SSH identities.
The SSH fixture routes to a separate configured owner environment on the same VM;
it establishes actual SSH/RPC use, not inter-host network recovery. Every dependent
stage stops on its first failure. Trust and connected-fleet screenshots are UI
evidence only. Add `--ui` for keyboard-driven checks of an Environments plan and its discard, Repository,
Keys and secrets, a Unicode draft of a yard name and its restoration on the same
remote candidate. These remain tests to run, not native proof from unit checks.
The helper does not measure resource/latency budgets, create running
yards or establish full UX/IME/platform/package behavior.
Each input lifetime has a fixed functional workload watchdog: 90 seconds locally,
360 seconds with `--remote`, and 600 seconds with `--remote --ui`. The expanded
SSH/UI scenarios include many guarded observations and physical steps. These are
test completion bounds, not product responsiveness limits; individual read, wait,
key and natural-close deadlines remain separate and unchanged.
The client does not retain each engine/SSH child's original wait status; observed
identity death after app-directed shutdown must not be reported as a child exit0.

`--prepared-assets` is not ported: it bound the runtime to helpers built from Subyard source
and an exported container image, and `wayland-short.py` refuses it. Every lifetime installs the
staged release assets and downloads the base image.

## Linux GTK ordinary resource baseline

The existing resource sampler has an explicit `--gtk` path for the current desktop. It is not
ported to hosted runners yet: `veranda-wayland-resources.py` and
`dev/e2e/veranda-memory-research.py` still require a leased `android-test` VM, and no workflow
runs them. Their engine argument is `bin/yard-engine` of a runtime staged with
`python3 dev/fetch-engines.py --release VERSION DIR`, as for the SHORT.
Its owning VM helper keeps the authentic same-candidate installed release preparation
above, including installed-engine byte equality and migration readiness. Use a fresh
8 GiB `android-test` VM for each backend, canonical product Incus Phase1 preparation,
and a fresh unprivileged group session for the **whole helper**, as in the SHORT recipe.
First run the one-launch prerequisite (explicit staged package and current engine):

```sh
python3 dev/e2e/veranda-wayland-resources.py /absolute/candidate.deb /absolute/DIR/runtime/bin/yard-engine --gtk --x11 --short
```

After its review, omit `--short` for 30 fresh app starts, then 30 seconds of settling
and 120 seconds idle in each acknowledged visible/minimized state. For Wayland omit
`--x11`; use another fresh VM, rather than inheriting the first platform teardown.
The one-launch result is `incomplete` for resource acceptance, even when its native
prerequisite succeeds. Over-limit complete measurements fail after retaining metrics.
Targets and hard limits follow the [resource budgets](https://github.com/subyard/subyard/blob/ed92cc1870874049235f28e858c605e7996cfa57/docs/reference/control-plane-architecture.md#veranda-resource-budgets).

Current GTK readiness observes exact PID/UID/start/executable and a complete bounded
owned AT-SPI tree: this computer connected, the page and the selected row of the default yard, 20
configured yard rows, the check with its 10 projects and enabled Refresh.
Incomplete trees are discarded and retried under one startup deadline; foreign nodes,
ambiguous apps and tree limits fail. A healthy configured owner cannot pass with an error
screen. The 200 loaded projects are bound to real `owner.inventory` preflight and the
existing typed client conversion; this does **not** claim 200 simultaneously rendered
project widgets. The physical SHORT checks the ten project names and the sections.

Startup means the first controllable accessibility fleet boundary, **not paint**.
Read-only AT-SPI/proc observation and command latency add measured startup overhead and
sampling gaps; observer/compositor processes are outside app sums, while GUI work answering
accessibility requests is included. RSS/PSS/CPU retain simultaneous GUI/local-Go/owned-SSH
accounting; current mean CPU includes the final post-state-query sample before its matching
elapsed endpoint, and sampled idle maxima include baseline/final endpoints. Historical
receipts retain their original accounting. Peaks are sampled maxima, not continuous
peak proof. Missing/partial metrics
cannot PASS. The sampler closes its observed app tree through owned cleanup after each
launch; natural close remains a separate SHORT assertion.

The fixture uses a private bus and owned Xvfb/Openbox at 1920×1080, or labwc/Pixman at
1920×1080@60 Hz, scale 1. X11 refresh rate is unmeasured. Resource children use the shipping GTK default/auto renderer with `GSK_RENDERER` unset,
recorded separately from the known compositor renderer and runtime packages. [`GSK_DEBUG=renderer`](https://sources.debian.org/src/gtk4/4.18.6%2Bds-2/gsk/gskrenderer.c/)
logs successful renderer/surface class pairs privately; per-launch
metrics retain distinct successful surfaces and report unknown when main-surface evidence
is missing/ambiguous/truncated. This instrumentation adds disclosed startup overhead and
does not prove hardware acceleration. Functional SHORT's explicit
Cairo selection remains separate. Window state is acknowledged
through exact-PID Openbox EWMH or singleton labwc foreign-toplevel state, not inferred from
sleep. No AT-SPI action/focus/text mutation is used. The historical explicit-binary
marker/WebKit research path remains available without `--gtk`, labelled separately.
Stress/event bursts, continuous refresh peaks, switch/snapshot/event-to-paint, recovery,
inactive/occluded states and package lifecycle are separate unmet gates; this ordinary
baseline does not promote them to PASS.

## Local GTK IBus composition probe

The SHORT's optional `--ime` mode is separate from `--remote --ui`: it runs two
local GUI lifetimes against the same genuine owner, without repeating SSH flows.
It adds `libglib2.0-bin` (the `gsettings` provider), `ibus`, `ibus-hangul`,
`ibus-gtk4` and `fonts-noto-cjk` only in this mode.
The fixture owns a foreground IBus daemon on a private address and bus, with
private HOME/XDG and keyfile settings; it records installed package/input hashes,
including the `gsettings` executable,
selects the `hangul` engine and verifies the two-set, initial-Latin, syllable-preedit
settings by readback. `GTK_IM_MODULE=ibus` explicitly tests the GTK module, including
on Wayland; it does not establish compositor-native input-method support.

In the `Yard name` entry of the `Create yard…` dialog of this computer, physical Shift+Space, `r`, `k`,
Shift+Space should compose ㄱ → 가 and commit U+AC00. No Hangul text injection,
clipboard, accessibility action or owner operation supplies that syllable.
Committed AT-SPI text must remain empty and the exact local-owner draft empty
or absent during both preedit capture stages; after commit both must equal U+AC00. The GUI
closes naturally and a second process must restore the same scoped draft/text.
The fixture captures `ime-preedit-consonant.png`, `ime-preedit-syllable.png` and
`ime-committed.png`; those are observations for separate native inspection.
GTK 4.18.6 keeps [preedit and committed text separate](https://github.com/GNOME/gtk/blob/4.18.6/gtk/gtktext.c#L4192-L4227); the [Entry AT-SPI getter](https://github.com/GNOME/gtk/blob/4.18.6/gtk/a11y/gtkatspitext.c#L486-L509) reads committed text.
Logical text/draft equality does not prove visible preedit, fonts or painted pixels.
Existing lifecycle ownership, physical-input guards and 90-second local input
budgets remain in force; actual package/schema/module and keyboard composition
compatibility still require native validation.

## Linux GTK package preparation

`python3 dev/package-veranda.py --version MAJOR.MINOR.PATCH` builds a separate
`subyard-veranda_<version>_<arch>.deb` with current stable Rust, locked dependencies and an
optimized, stripped native artifact. The required stable version is the shared
Yard/Veranda product version, passed to the native client through
`VERANDA_PRODUCT_VERSION`; internal Cargo package versions remain unchanged.
The builder explicitly selects `+stable` regardless of its working directory or
`RUSTUP_TOOLCHAIN` override and records the actual compiler version in package provenance.
This builder leaves core bootstrap, runtime packaging and CLI updates independent.

Native Linux amd64/arm64 preparation requires the Rust toolchain, GTK4 development
SDK, pkg-config, Debian packaging tools, desktop-file-utils and AppStream. Optional
`--sdk-root` and `--sdk-debs` take an extracted published Debian SDK and its original
DEBs; dependency derivation uses their real symbol/shlibs metadata without installing
packages. Missing metadata stops preparation. No private patched dependencies are used.
Outputs and Cargo target cache default to `.build/veranda-package/`.
Output paths are checked canonically before writes; parent traversal and symlink
aliases are rejected. Owning Rust source/manifest/notice paths must have ordinary
parents, and actual Cargo dep-info must refer to inventoried public inputs or
generated outputs inside the selected target cache. Ignored source inputs cannot
silently escape the provenance inventory.

A crate that contains no license text stops the build. `dev/crate-licenses/` holds the original texts for
such crates, and `sources.json` records where each one is from. An entry serves only its exact crate and
version: for a new version, look for the text at the new revision before changing the entry.

The DEB contains the GUI, the helpers `/usr/libexec/subyard-veranda/askpass` and
`/usr/libexec/subyard-veranda/update` (mode 0755, linked to the C runtime only), the polkit
policy for update and restore, `org.subyard.Veranda` desktop/icon/AppStream assets,
root MIT license, actual resolved Rust dependency notices and sanitized build metadata.
Files/directories have fixed modes and root package ownership. System shared-library
dependencies come from dpkg-shlibdeps; openssh-client supplies the system SSH transport
and agent tools, and curl downloads releases. The update helper runs through pkexec and uses
dpkg-repack to save the previous version. For updates and restores, apt-get satisfy handles
dependencies and dpkg installs the local file directly. A half-installed Veranda is restored
with dpkg alone so apt cannot fetch a replacement for it. The helper checks the resulting
version, state and files before reporting success. The icons of Veranda and most icons of
libadwaita are SVG files, so the package
also depends on their loader, librsvg2-common, which GTK only recommends, and on
adwaita-icon-theme. `subyard-veranda --check-icons` says whether every icon can be drawn; the
package lifecycle runs it where only the dependencies are installed. GTK/GLib and their transitive OS packages are system dependencies,
excluded from the GUI payload. Yard/Incus/runtime are not bundled. Local owners need
Yard installed separately; remote owners need a Subyard release in the
[admitted release](../docs/development.md#engine-admission) and an existing system SSH agent. VS Code, supported external terminals and host htop are
optional external session tools; native availability checks report missing tools.

Detached SHA256, manifest and provenance bind the DEB/ELF, version, dependencies,
locked build metadata and actual public source paths/bytes/modes, including dirty and
untracked inputs. They contain no environment dump, private files or cache absolute
paths. `python3 dev/check-veranda-package.py <deb> --runtime-version` validates the
real package without installing, including headless `--version` without GTK/owner/store
initialization; native shared libraries must be available for that optional check.
Manifest metrics separate compressed GUI bytes, regular-file payload bytes and Debian
Installed-Size from engine/system dependencies. Clean-machine dependency download/disk
costs require actual install evidence; a package build supplies no such measurement.

`dev/e2e/veranda-package.sh <baseline.deb> <candidate.deb>` is an install/upgrade/rollback
helper for allocated VMs or disposable GitHub-hosted runners. VMs require `SUBYARD_E2E_VM=1`
and `/run/subyard-e2e-lease.json`; hosted runners require both `GITHUB_ACTIONS=true` and
`RUNNER_ENVIRONMENT=github-hosted`. It accepts validated ascending stable versions, checks
CLI bytes and `$XDG_DATA_HOME/subyard/veranda` preservation, accounts for incremental
OS dependencies and observes actual GTK accessibility readiness plus natural close and
observed owned-child cleanup. Its readiness outcome may be a fleet or actionable owner
error; it does not establish complete owner/session/IME/resource acceptance. Native
clean-machine lifecycle, crash/recovery, platform, signing and release gates remain open.
The normal apt install/upgrade/rollback sequence and dependency cost snapshots finish
before any GUI test tools are installed, so GTK libraries also used by Openbox/GI/AT-SPI
remain ordinary GUI costs. Metrics distinguish cumulative dependencies since that clean
baseline, newly added packages per phase and the phase's OS installed-size change;
rollback may retain upgrade dependencies. Fixture-only tools are then installed for a
second install/upgrade/rollback sequence that checks physical GTK launch/close. Its
warm-cache apt logs are separate and cannot stand in for clean-machine download costs.
On X11 each launch waits until Openbox owns `WM_S0` and its live `_NET_SUPPORTING_WM_CHECK`
window, then the driver waits until the app's single window is in `_NET_CLIENT_LIST` and is
`_NET_ACTIVE_WINDOW` before Alt+F4, repeated until the app shows that it is closing or exits.
Xvfb and Openbox readiness and the app's exit are waited for while their processes keep working
(faults, CPU time, reads), failing after a stall or a 60-second hang guard, because the first
start on a fresh runner reads a cold image disk. A failed GTK phase prints the launcher log and
the Xvfb, Openbox, driver and app stderr tails; the CI job uploads the fixture's top-level logs.
The `native.yml` package job builds and checks both fixture versions before running this helper
on Ubuntu 24.04 amd64. Its preinstalled build SDK makes dependency metrics unsuitable for
clean-machine cost acceptance.

For a separate fresh-VM Wayland package lifecycle (refused on hosted runners), use the optional prefix
`dev/e2e/veranda-package.sh --wayland <baseline.deb> <candidate.deb>`; omitting it
retains X11. Both functional GTK paths force Cairo. The Wayland compositor is
owned headless Labwc/Pixman with Xwayland disabled, initially empty before each
launch; window attribution is subsequent singleton `org.subyard.Veranda` app-ID,
not exact PID identity (the protocol has no PID query). These checks do not supply
default-renderer/resource or connected-owner acceptance.
