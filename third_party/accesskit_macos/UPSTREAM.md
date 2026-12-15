# Upstream contribution package — macOS geometry notifications

This vendored fork carries two additions to `accesskit_macos` 0.26.2 (search
marker: `OPENAPP-PATCH-LAYOUT-CHANGED`) that together fix a real,
owner-verified VoiceOver defect. This file is the paste-ready material for
filing the issue/PR against <https://github.com/AccessKit/accesskit>. The
repo owner files upstream himself; nothing in this repo pushes to upstream
remotes. Delete this directory (and switch the workspace's
`accesskit_macos = { package = "openapp-accesskit-macos", ... }` entry back to
the upstream crate) once the upstream change ships. The copy is published as
`openapp-accesskit-macos` so applications built from crates.io get it too.

> **History note:** an earlier draft of this proposal (2026-07-12, round 6)
> suggested posting `NSAccessibilityLayoutChangedNotification` on the NSView
> with an `NSAccessibilityUIElementsKey` array of every moved element. That
> design is WRONG and made VoiceOver worse — do not resurrect it. Per the
> AppKit header, `NSAccessibilityUIElementsKey` marks elements VoiceOver
> should treat as added/changed (a move-focus/re-announce signal), and no
> browser engine posts layout notifications on the view. The proposal below
> is the corrected, live-verified design.

## Draft issue text

**Title:** macOS adapter emits no geometry notifications — VoiceOver cursor
goes stale over scrolled/moved content

**Body:**

When content moves under a stationary VoiceOver cursor (the canonical case:
the user scrolls a viewport while the VO cursor sits on an element inside
it), the macOS adapter gives VoiceOver no signal that geometry changed. The
VO cursor highlight stays drawn at the element's old frame until some
unrelated trigger (pointer motion, VO navigation) makes VoiceOver re-read
it. The element's `accessibilityFrame` is correct the whole time — the
adapter resolves frames live from current tree state and platform-node
identity is stable across updates — but VoiceOver does not poll geometry,
so nothing prompts the re-read.

`platforms/macos/src/event.rs` currently emits notifications only for
focus, value, title, selected-text, selected-rows, live regions, and node
destruction. Nothing fires on a bounds/transform change.

Parity note: the Unix adapter already emits geometry events —
`ObjectEvent::BoundsChanged` on a `raw_bounds_and_transform()` delta — so
this brings macOS to parity with AT-SPI rather than inventing a new
cross-platform obligation. (Windows emits nothing; `BoundingRectangle` is
not in its diffed property set.)

What the browser engines do was a genuine surprise and shapes the design:

- Chromium (`browser_accessibility_manager_mac.mm`) explicitly
  early-returns on `SCROLL_HORIZONTAL/VERTICAL_POSITION_CHANGED`
  ("Currently unused events on this platform") and has no handler for
  bounds changes — it posts *nothing* on scroll, on any object.
- WebKit (`AXObjectCacheMac.mm`) has no ScrollPositionChanged case;
  frames are recomputed live per query (`screenRelativePosition()`).
- Firefox (`accessible/mac`) handles no scroll/layout/moved event.

So "post *something* on every bounds change" is not the browser recipe —
the browsers simply accept the stale-highlight behavior. AccessKit can do
better with two small, complementary pieces (both validated live in a
production AccessKit consumer, the OpenApp framework):

1. **Element-targeted `NSAccessibilityLayoutChangedNotification`, batched
   one per `TreeUpdate`.** The event generator's `node_updated` compares
   `old_node.bounding_box()` vs `new_node.bounding_box()` (after the
   Include-filter early-return); if any node moved, `into_result` queues
   ONE `LayoutChanged` event. At raise time the target resolves to the
   focused node (filtered-Include), falling back to the tree root — never
   the NSView, and with **no userInfo**: per the AppKit header,
   `NSAccessibilityUIElementsKey` means "elements added/changed" and makes
   VoiceOver move focus/re-announce, which at scroll rate is catastrophic
   (Chromium's code comments also warn eager LayoutChanged posts cause
   repeated VO re-announces — the one-per-update batching is load-bearing).

2. **A host-driven scroll-settle focus re-read:
   `Adapter::scroll_settled_event() -> Option<QueuedEvents>`** (surfaced on
   `SubclassingAdapter`). Returns queued events that re-post
   `NSAccessibilityFocusedUIElementChangedNotification` on the
   still-focused node — the one documented trigger that makes VoiceOver
   re-read an element's frame and re-anchor its cursor highlight. The host
   toolkit calls it ONCE per scroll gesture (coalesced to scroll settle —
   OpenApp uses ~200 ms after the last viewport-offset write), never per
   frame; per-frame posting trains VoiceOver to ignore the signal. Only
   the adapter can implement this: the platform-node objects live in its
   private registry, and the focused node comes from its consumer-tree
   state. Cost: one VO re-announce of the focused element per gesture.
   Verified result: the VO cursor highlight visibly snaps to the moved
   element's new position after scrolling — behavior Safari/Chrome/Firefox
   do not have.

Piece 1 alone did not produce cursor re-anchoring in our testing; piece 2
is what makes it work. We propose both (1 is cheap and matches the
notification's documented contract; 2 is the user-visible win), but 2 can
stand alone.

Reference implementation: OpenApp's vendored fork of accesskit_macos
0.26.2, changes marked `OPENAPP-PATCH-LAYOUT-CHANGED` in `src/event.rs`
(QueuedEvent::LayoutChanged + moved-detection + batching), `src/adapter.rs`
(`scroll_settled_event`), and `src/subclass.rs` (surface method). Happy to
turn it into a PR.

**Not related / not duplicates (surveyed 2026-07-12 at upstream `main`
e1f63acb):** #580 (bounds representation in the core API), #6 (events
design umbrella), #20 (Windows structure-change analogue), discussion #542
(VO slowness, root-caused to consumer-side bounds churn, closed). PR #196
(live regions) is the code-pattern precedent for posting new notification
kinds from the event generator.

## Filing checklist (owner)

1. Re-check upstream `main` for movement in `platforms/macos/src/event.rs`
   since e1f63acb (last touch was #655, 2026-01-10).
2. File the issue with the body above; offer the PR.
3. On maintainer interest: fork, apply the `OPENAPP-PATCH-LAYOUT-CHANGED`
   hunks from this directory (drop the `OPENAPP_AX_DEBUG` eprintln
   instrumentation and this file), adapt naming to maintainer taste
   (`scroll_settled_event` is bikesheddable), add a doc-comment example of
   host-side settle coalescing.
4. After it ships in a release: delete `third_party/accesskit_macos/`, the
   workspace `exclude`, and the `package = "openapp-accesskit-macos"`
   rename; bump the dependency; keep OpenApp's runtime settle countdown (it drives the new
   API regardless of vendored-vs-released).

## Further vendored patch — live field descriptions (`OPENAPP-PATCH-FIELD-DESCRIPTION`)

Added 2026-11 with the PropertyInspector / FilterBuilder / FormDialog
field-relations work. Not part of the geometry-notifications proposal above;
file it separately if upstream wants it.

- **What:** `accessibilityHelp` (`src/node.rs`, `NodeWrapper::description` is
  removed) now resolves through the new `src/field_description.rs`, which joins
  the node's own `description` with the value (else label) of every node named
  by its `described_by` relation and its `error_message` relation, de-duplicated,
  `". "`-separated.
- **Why:** a form field's help text and its validation error are separate nodes
  the host updates on their own. Stock 0.26.2 reads only the field's own
  `description`, so a host had to copy the help/error text into every field and
  republish the field on each change. Resolving the relations at read time means
  an error-message node that changes publishes only itself, and VoiceOver's next
  read of the field speaks the current text. No label copy, no per-control cache.
- **Upstream shape:** the same resolution belongs in
  `platforms/macos/src/node.rs` (`accessibilityHelp`); `described_by` /
  `error_message` already exist in the core schema, and the Windows adapter
  exposes `described_by` through UIA's `DescribedBy` property, so this brings
  macOS to parity.
- **Coverage:** `crates/openapp-widgets/tests/behav_51/behav_widget_buildout.rs`
  compiles `field_description.rs` by path and checks that every composite
  field's focus target publishes the error-message relation
  (`shared_field_relations_reach_composite_focus_target`). The macOS read
  itself (VoiceOver speaking the joined help) has no automated test yet.

## Published copy — builds on every host (OpenApp)

Published as `openapp-accesskit-macos`. Its Objective-C dependencies (`objc2`,
`objc2-app-kit`, `objc2-foundation`) are `cfg(target_os = "macos")` target
dependencies and `src/lib.rs` carries `#![cfg(target_os = "macos")]`, so on other
hosts the crate is empty and builds (`objc-sys` refuses to build off Apple
platforms). `cargo package` resolves every platform's dependencies, so the
publishability audit packages and verify-builds this copy on Linux too. Nothing
changes on macOS. Not an upstream candidate.
