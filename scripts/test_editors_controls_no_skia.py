#!/usr/bin/env python3
"""Portable editor/control tests; --module name=path selects explicit source modules."""
import argparse
import json
from pathlib import Path
import tempfile
from portable_harness import ROOT, dependency, run, value, write_project

deps = {
    "openapp-a11y": {},
    "openapp-style": {},
    "openapp-widgets": {"default-features": False, "features": ["__test-support"]},
    "openapp-widget": {"default-features": False, "features": ["__runtime-internal"]},
    "openapp-text": {"default-features": False},
    "openapp-scene": {"default-features": False},
    "openapp-signals": {"features": ["__test-support"]},
    "openapp-geo": {},
    "openapp-platform": {"default-features": False, "features": ["__test-mock-os"]},
    "openapp-model": {},
    "openapp-grid": {"features": ["__test-support"]},
    "openapp-platform-services": {"default-features": False},
    "openapp-paint": {"default-features": False},
    "openapp-i18n": {"features": ["__test-support"]},
    "openapp-test-worker": {},
}
modules = {
    'format_locale': ROOT / 'crates/openapp-widgets/src/format_locale.rs',
    'pickers_dialogs_unification': ROOT / 'crates/openapp-widgets/tests/misc_24/pickers_dialogs_unification.rs',
    'button_unification': ROOT / 'crates/openapp-widgets/tests/misc_24/button_unification.rs',
    'pseudo_state_paint': ROOT / 'crates/openapp-widgets/src/pseudo_state_paint.rs',
    'surface_fallback': ROOT / 'crates/openapp-widgets/src/surface_fallback.rs',
    'shared_policy_regressions': ROOT / 'crates/openapp-widgets/tests/misc_23/shared_policy_regressions.rs',
    'build_policy': ROOT / 'crates/openapp-paint/src/build_policy.rs',
    'trace_string': ROOT / 'crates/openapp-platform/src/trace_string.rs',
    'text_ax': ROOT / 'crates/openapp-widgets/src/text_ax.rs',
    'six_regressions': ROOT / 'crates/openapp-widgets/tests/misc_23/post194_six_regressions.rs',
    'prepared_find_query': ROOT / 'crates/openapp-widgets/src/prepared_find_query.rs',
    'editor_unification': ROOT / 'crates/openapp-widgets/tests/misc_24/editor_unification.rs',
    'grid_cells': ROOT / 'crates/openapp-grid/tests/misc_1/reactive_address_identity.rs',
    'preferences': ROOT / 'crates/openapp-platform-services/tests/misc_3/behav_p61_preferences_roundtrip.rs',
    'numeric_domain': ROOT / 'crates/openapp-widgets/src/numeric_domain.rs',
    'scene_input': ROOT / 'crates/openapp-scene/tests/misc_2/audit_scene_input_and_repaint.rs',
    'post194': ROOT / 'crates/openapp-widgets/tests/misc_23/post194_followup.rs',
    'post193': ROOT / 'crates/openapp-widgets/tests/misc_23/post193_unification.rs',
    'regressions': ROOT / 'crates/openapp-widgets/tests/misc_23/unification_editors_controls.rs',
}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--module", action="append", default=[])
    options, cargo_args = parser.parse_known_args()
    selected = modules
    if options.module:
        selected = {}
        for item in options.module:
            name, path = item.split("=", 1)
            if not name.isidentifier() or not name.isascii():
                parser.error("module names must be ASCII identifiers")
            selected[name] = (ROOT / path).resolve()
    # numeric_domain's private locale adapter delegates through the same owner
    # as production; explicit module selection must retain that dependency.
    if 'numeric_domain' in selected and 'format_locale' not in selected:
        selected = {'format_locale': modules['format_locale'], **selected}
    with tempfile.TemporaryDirectory(prefix="openapp-editors-controls-") as folder:
        project = Path(folder)
        (project / "src").mkdir()
        lines = ['[package]', 'name = "editors-controls-no-skia"', 'version = "0.1.0"',
                 'edition = "2021"', '[workspace]', '[dependencies]']
        for name, config in deps.items():
            lines.append(f'{value(name)} = {value({"path": str(ROOT / "crates" / name), **config})}')
        for name in ["regex", "regex-syntax", "tempfile", "unicode-segmentation"]:
            lines.append(f'{value(name)} = {value(dependency({"workspace": True}, name))}')
        write_project(project, lines)
        source = 'pub use openapp_geo::Locale;\npub use openapp_paint::cache;\n'
        for name, path in selected.items():
            source += f'#[cfg(test)]\n#[path = {json.dumps(str(path))}]\nmod {name};\n'
        (project / "src/lib.rs").write_text(source)
        run(project, ["cargo", "test", "--manifest-path", str(project / "Cargo.toml"), *cargo_args])

if __name__ == "__main__":
    main()
