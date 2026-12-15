//! Consolidated test target `e2e_t1` — the **Card T1** e2e suite from the
//! 2026-09-02 codebase audit (§7): multi-window wake, teardown and focus-seam
//! witnesses driven through the real platform `App` frame order. Every scripted
//! count scales by `OPENAPP_STRESS_DIVISOR`.
//!
//! Add new tests as new modules here (house rule: one family target, never a
//! stray top-level `tests/*.rs`). Run one module:
//! `cargo nextest run -p openapp-widget -E "test(<module>::)"`.

mod harness;

mod e2e_t1_menu_focus_close;
mod e2e_t1_wake_teardown;
mod e2e_t1_widget_dirty_owner;

// CARD X2 (audit 2026-09): focus choke-point + runtime-seam witnesses.
mod e2e_t1_focus_seam; // A1-04(ii) — inbound AX Action::Focus routes the choke point
mod e2e_t1_focus_seam_popup; // A1-04(i) — popup-body focus_request routes the choke point
mod e2e_t1_set_focus_seam; // A1-06 — Runtime::set_focus/blur public transition seam
mod e2e_t1_set_root_disposes; // A1-12 — set_root disposes the displaced subtree

// CARD Y9 (audit 2026-09): partial-repaint invariant witness for the wave-2
// runtime rewrites (X1 owner-scoped scrub/attribution, X2 focus/hover choke
// point, X10 keyed deferred-popup queue) — two-window dispatch-driven stream,
// per-widget/idle/cross-window auditors on the `widget::paint` trace span.
mod e2e_t1_partial_repaint_invariant;
