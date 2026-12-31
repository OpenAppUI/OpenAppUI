#!/usr/bin/env python3
"""scripts/skia_prebuilt.py — build, package, verify and fetch OUR OWN prebuilt Skia.

OpenApp builds Skia from its own patched source, so no upstream rust-skia archive
fits, and the patched bindings have no from-source fallback in an application
build. This script lets CI (`.github/workflows/skia-binaries-source.yml`) pay the
from-source Skia build ONCE per (skia-bindings version, target, feature set) and
publish the result as a GitHub Release asset that every later build downloads
instead. The feature sets are never listed here: `plan` reads them from the
workspace (`cargo tree`), once for the whole workspace and once for its CPU-only
variant, and the source workflow names the ones it builds.

It relies only on skia-bindings' documented knobs plus its build-script output:

  * `SKIA_BINARIES_URL` — a URL template (`{tag}`, `{key}`) the build script
    downloads the archive from; `file://` URLs are supported. Consumers download
    the release asset first (`fetch`, plain HTTPS, no GitHub login) and point the
    variable at the local file, so the build itself never touches the network.
  * The build script prints `TRYING TO DOWNLOAD AND INSTALL SKIA BINARIES: {tag}/{key}`
    and `DOWNLOAD AND INSTALL SUCCEEDED`, and emits `rustc-link-search` /
    `rustc-link-lib=static=` lines. `build` reads the key and the library list from
    there instead of re-implementing skia-bindings' key function, so the archive
    name is always the one consumers ask for.

Archive layout (same as rust-skia's): `skia-binaries-{key}.tar.gz` containing one
`skia-binaries/` directory with the static libraries, `bindings.rs`, `skia-defines.txt`, `icudtl.dat`
(Windows), `key.txt`, `tag.txt` and `LICENSE_SKIA`.

Subcommands:

    plan    — per target: the skia-bindings version and feature set this workspace
              resolves (`cargo tree`), the predicted key, and whether the release
              already carries it. Emits the CI build matrix.
    build   — build rust-skia's own, unpatched Skia from source for ONE target in a
              throwaway crate (outside the workspace, same Cargo.lock + toolchain)
              and package the archive. The vendored bindings need OpenApp's Skia
              patches, so their archives come from `build-source`.
    build-source — build Skia for ONE target from a checkout of the pinned commit
              with OpenApp's patch series applied, through the vendored bindings,
              offline, and package the archive with a source-build record.
    verify  — rebuild that throwaway crate against the archive via `file://`, fail
              unless the build script installed it, and run a text-layout smoke
              binary when the target is the host.
    fetch   — consumer side: download the host's archives from the release of
              RELEASE_REPO (or `--repo`) over HTTPS, check each against its
              qualification receipt, and print (or append to $GITHUB_ENV) the
              matching SKIA_BINARIES_URL. The receipt is checked here and nowhere
              else: the build script installs whatever archive SKIA_BINARIES_URL
              names when its key matches, so a URL set by hand is not qualified
              unless `verify` wrote a receipt for that archive.

Every subcommand is fail-closed: anything it cannot account for is a non-zero exit.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
# The GitHub repository whose releases host the prebuilt archives; `fetch --repo`
# overrides it (a fork that publishes its own archives).
RELEASE_REPO = "OpenAppUI/OpenAppUI"
GITHUB_API = "https://api.github.com"
ARCHIVE_DIR = "skia-binaries"
QUALIFICATION_SUFFIX = ".qualified-v1.json"
# skia-bindings features that do not change the compiled binaries, so rust-skia's
# key omits them. Only used for the PREDICTED key in `plan`; `build` always reads the
# real key from the build script.
NON_KEY_FEATURES = {"binary-cache", "default", "embed-icudtl"}

TRY_RE = re.compile(r"TRYING TO DOWNLOAD AND INSTALL SKIA BINARIES: (\S+?)/(\S+)")
LINK_LIB_RE = re.compile(r"^cargo::?rustc-link-lib=static=(\S+)$")
LINK_PLAIN_LIB_RE = re.compile(r"^cargo::?rustc-link-lib=([^=\s]+)$")
LINK_SEARCH_RE = re.compile(r"^cargo::?rustc-link-search=(?:native=)?(.+)$")

SMOKE_MAIN = r"""
use skia_safe::textlayout::{FontCollection, ParagraphBuilder, ParagraphStyle, TextStyle};
use skia_safe::{surfaces, Color, FontMgr};

fn main() {
    let mut surface = surfaces::raster_n32_premul((320, 64)).expect("raster surface");
    surface.canvas().clear(Color::WHITE);

    let mut fonts = FontCollection::new();
    fonts.set_default_font_manager(FontMgr::new(), None::<&str>);
    let mut builder = ParagraphBuilder::new(&ParagraphStyle::new(), fonts);
    let mut style = TextStyle::new();
    style.set_color(Color::BLACK);
    style.set_font_size(24.0);
    builder.push_style(&style);
    builder.add_text("OpenApp prebuilt Skia");
    let mut paragraph = builder.build();
    paragraph.layout(320.0);
    paragraph.paint(surface.canvas(), (0.0, 0.0));

    println!(
        "skia prebuilt smoke OK: paragraph {}x{}",
        paragraph.max_intrinsic_width(),
        paragraph.height()
    );
}
"""


def die(msg: str) -> "NoReturn":  # noqa: F821
    print(f"skia_prebuilt: {msg}", file=sys.stderr)
    sys.exit(1)


def log(msg: str) -> None:
    print(f"skia_prebuilt: {msg}", file=sys.stderr, flush=True)


def run(cmd: list[str], **kw) -> subprocess.CompletedProcess:
    log("$ " + " ".join(cmd))
    return subprocess.run(cmd, **kw)


def host_triple() -> str:
    out = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    for line in out.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    die("could not read the host triple from `rustc -vV`")


# The workspace's rust-skia bindings are OpenApp's published copies, renamed so a
# crates.io build of OpenApp gets the patched sources (third_party/rust_skia_m158).
BINDINGS_PACKAGE = "openapp-skia-bindings"
SAFE_PACKAGE = "openapp-skia-safe"


def lock_version(package: str) -> str:
    text = (REPO_ROOT / "Cargo.lock").read_text(encoding="utf-8")
    versions = re.findall(
        r'\[\[package\]\]\nname = "' + re.escape(package) + r'"\nversion = "([^"]+)"', text
    )
    if len(versions) != 1:
        die(f"expected exactly one {package} in Cargo.lock, found {versions or 'none'}")
    return versions[0]


def resolved_features(target: str) -> list[str]:
    """The skia-bindings features the WHOLE workspace resolves for `target`."""
    out = run(
        ["cargo", "tree", "--workspace", "-e", "features", "-i", BINDINGS_PACKAGE,
         "--target", target, "--color", "never"],
        cwd=REPO_ROOT, capture_output=True, text=True,
    )
    if out.returncode != 0:
        sys.stderr.write(out.stderr)
        die(f"`cargo tree` failed for {target}")
    feats = sorted(set(re.findall(re.escape(BINDINGS_PACKAGE) + r' feature "([A-Za-z0-9_-]+)"', out.stdout)))
    return [f for f in feats if f != "default"]


def vcs_half_hash() -> str | None:
    """rust-skia's key starts with the first 20 hex digits of the rust-skia commit the
    bindings were copied from, pinned as `RUST_SKIA_COMMIT` in their build support."""
    meta = run(["cargo", "metadata", "--format-version", "1", "--locked"],
               cwd=REPO_ROOT, capture_output=True, text=True)
    if meta.returncode != 0:
        return None
    for pkg in json.loads(meta.stdout)["packages"]:
        if pkg["name"] == BINDINGS_PACKAGE:
            source = Path(pkg["manifest_path"]).parent / "build_support" / "cargo.rs"
            try:
                found = re.search(r'RUST_SKIA_COMMIT: &str = "([0-9a-f]{40})"',
                                  source.read_text(encoding="utf-8"))
            except OSError:
                return None
            return found.group(1)[:20] if found else None
    return None


def predicted_key(half_hash: str, target: str, features: list[str]) -> str:
    key_feats = sorted(f for f in features if f not in NON_KEY_FEATURES)
    return "-".join([half_hash, target, *key_feats]) if key_feats else f"{half_hash}-{target}"


def release_assets(repo: str, tag: str) -> set[str]:
    out = subprocess.run(["gh", "release", "view", tag, "--repo", repo, "--json", "assets"],
                         capture_output=True, text=True)
    if out.returncode != 0:
        return set()  # no release yet
    return {a["name"] for a in json.loads(out.stdout)["assets"]}


# --------------------------------------------------------------------------- plan

# The images the published archives are built on; the build matrix of
# `.github/workflows/skia-binaries-source.yml` names the same ones. The Linux image
# sets the glibc / libstdc++ floor of every app that links the archive
# (docs/build/LINUX_BUILD.md, "Supported distributions").
RUNNERS = {
    "aarch64-apple-darwin": "macos-15",
    "x86_64-apple-darwin": "macos-15-intel",
    "x86_64-pc-windows-msvc": "windows-2022",
    "x86_64-unknown-linux-gnu": "ubuntu-24.04",
}


def cmd_plan(args: argparse.Namespace) -> None:
    version = lock_version(BINDINGS_PACKAGE)
    safe_version = lock_version(SAFE_PACKAGE)
    tag = f"skia-binaries-{version}"
    half = vcs_half_hash()
    existing = release_assets(args.repo, tag) if args.repo else set()
    include = []
    for target in args.targets.split(","):
        feats = resolved_features(target)
        if not feats:
            die(f"skia-bindings is not in the {target} dependency graph")
        variants = [feats]
        cpu = [f for f in feats if f not in {"metal", "vulkan", "gl", "egl", "x11", "wayland", "d3d"}]
        if cpu != feats:
            variants.append(cpu)
        for feats in variants:
            key = predicted_key(half, target, feats) if half else None
            asset = f"skia-binaries-{key}.tar.gz" if key else None
            have = bool(asset and asset in existing and asset + QUALIFICATION_SUFFIX in existing)
            log(f"{target}: features={','.join(feats)} key={key} published={have}")
            if have and not args.force:
                continue
            include.append({
                "target": target,
                "runner": RUNNERS.get(target, "ubuntu-latest"),
                "features": ",".join(feats),
                "predicted_key": key or "",
                "variant": "-".join(f for f in feats if f not in NON_KEY_FEATURES),
            })
    plan = {
        "tag": tag,
        "skia_bindings": version,
        "skia_safe": safe_version,
        "matrix": {"include": include},
        "any": bool(include),
    }
    print(json.dumps(plan, indent=2))
    if gh_out := os.environ.get("GITHUB_OUTPUT"):
        with open(gh_out, "a", encoding="utf-8") as fh:
            fh.write(f"tag={tag}\n")
            fh.write(f"skia_safe={safe_version}\n")
            fh.write(f"matrix={json.dumps(plan['matrix'])}\n")
            fh.write(f"any={'true' if include else 'false'}\n")


# ----------------------------------------------------------------- probe crate

def vendored_rust_skia(skia_safe: str) -> Path:
    """The vendored rust-skia (`third_party/rust_skia_*`) whose skia-safe is `skia_safe`:
    rust_skia_openapp for 0.97.2, rust_skia_m158 for 0.158.0."""
    for vendor in sorted((REPO_ROOT / "third_party").glob("rust_skia_*")):
        manifest = vendor / "skia-safe" / "Cargo.toml"
        if manifest.is_file() and re.search(rf'^version = "{re.escape(skia_safe)}"$',
                                            manifest.read_text(encoding="utf-8"), re.M):
            return vendor
    die(f"no vendored rust-skia under third_party/ carries skia-safe {skia_safe}")


def vendored_package_name(crate_dir: Path) -> str:
    """The `[package] name` of a vendored crate (`skia-safe`, or a renamed copy)."""
    text = (crate_dir / "Cargo.toml").read_text(encoding="utf-8")
    found = re.search(r'^\[package\][^\[]*?^name = "([^"]+)"', text, re.M | re.S)
    if not found:
        die(f"no [package] name in {crate_dir / 'Cargo.toml'}")
    return found.group(1)


def make_probe_crate(work: Path, skia_safe: str, features: list[str], *, qualified: bool = False) -> Path:
    """A throwaway crate OUTSIDE the workspace that depends on skia-safe with exactly
    the workspace's resolved skia-bindings features (skia-safe forwards the same
    names). It reuses the workspace Cargo.lock and toolchain so the versions match."""
    crate = work / "probe"
    (crate / "src").mkdir(parents=True, exist_ok=True)
    # The workspace always enables `embed-icudtl` (a non-key feature): without it
    # the smoke finds no icudtl.dat next to the binary on Windows and ICU fails.
    if "embed-icudtl" not in features:
        features = [*features, "embed-icudtl"]
    feat_list = ", ".join(json.dumps(f) for f in features)
    (crate / "Cargo.toml").write_text(
        "[package]\n"
        'name = "openapp-skia-prebuilt-probe"\n'
        'version = "0.0.0"\n'
        'edition = "2021"\n'
        "publish = false\n\n"
        "[workspace]\n\n"
        "[dependencies]\n"
        f'skia-safe = {{ version = "={skia_safe}", default-features = false, '
        f"features = [{feat_list}] }}\n",
        encoding="utf-8",
    )
    if qualified:
        vendor = vendored_rust_skia(skia_safe)
        renamed = vendored_package_name(vendor / "skia-safe")
        if renamed == "skia-safe":
            with (crate / "Cargo.toml").open("a", encoding="utf-8") as manifest:
                manifest.write("\n[patch.crates-io]\n")
                for name in ("skia-safe", "skia-bindings"):
                    path = vendor / name
                    manifest.write(f'{name} = {{ path = {json.dumps(str(path))} }}\n')
        else:
            # A renamed copy cannot patch crates.io's skia-safe: depend on it directly.
            text = (crate / "Cargo.toml").read_text(encoding="utf-8").replace(
                f'skia-safe = {{ version = "={skia_safe}", ',
                f'skia-safe = {{ package = "{renamed}", version = "={skia_safe}", '
                f"path = {json.dumps(str(vendor / 'skia-safe'))}, ")
            (crate / "Cargo.toml").write_text(text, encoding="utf-8")
    smoke = SMOKE_MAIN
    if qualified:
        smoke = smoke.replace("paragraph.layout(320.0);", """paragraph.layout_with_first_line_indent(320.0, 12.0);
    assert!(paragraph.height() > 0.0);
    assert!(paragraph.max_intrinsic_width() > 0.0);
    paragraph.paint_lines(surface.canvas(), (0.0, 0.0), 0..paragraph.line_number());""")
    (crate / "src" / "main.rs").write_text(smoke.lstrip(), encoding="utf-8")
    shutil.copy2(REPO_ROOT / "Cargo.lock", crate / "Cargo.lock")
    toolchain = REPO_ROOT / "rust-toolchain.toml"
    if toolchain.exists():
        shutil.copy2(toolchain, crate / "rust-toolchain.toml")
    return crate


def build_script_output(target_dir: Path, target: str) -> tuple[str, Path]:
    """Return (text, path) of the skia-bindings build-script `output` for this build."""
    candidates = sorted(
        (target_dir / target / "debug" / "build").glob("*skia-bindings-*/output"),
        key=lambda p: p.stat().st_mtime,
    )
    for path in reversed(candidates):
        text = path.read_text(encoding="utf-8", errors="replace")
        if "rustc-link-lib" in text:
            return text, path
    die(f"no skia-bindings build-script output under {target_dir}")


def cargo_build(crate: Path, target: str, target_dir: Path, env: dict[str, str]) -> None:
    # `env` always carries SKIA_BINARIES_URL, so a value from the caller's shell never leaks in.
    full_env = {**os.environ, "CARGO_TARGET_DIR": str(target_dir), **env}
    # Not `--locked`: cargo must prune the copied workspace lockfile down to this crate.
    # The versions it keeps are the workspace's; the skia-bindings pin is checked below.
    rc = run(["cargo", "build", "--target", target], cwd=crate, env=full_env).returncode
    if rc != 0:
        die(f"cargo build failed for {target} (exit {rc})")
    want = lock_version(BINDINGS_PACKAGE)
    got = re.findall(r'name = "(?:openapp-)?skia-bindings"\nversion = "([^"]+)"',
                     (crate / "Cargo.lock").read_text(encoding="utf-8"))
    if got != [want]:
        die(f"probe crate resolved skia-bindings {got}, workspace pins {want}")


# skia-bindings appends `-O<OPT_LEVEL>` to Skia's cflags (except on Windows), after
# GN's own `-O3`, and the probe crates build in the dev profile, where OPT_LEVEL is 0:
# Skia would be compiled unoptimized. The archive key does not record the profile.
SKIA_BUILD_PROFILE_ENV = {"CARGO_PROFILE_DEV_OPT_LEVEL": "3"}


def file_url(path: Path) -> str:
    # skia-bindings strips `file://` and opens the rest as a path, so a Windows path
    # must stay `C:/...` (no third slash); a POSIX path brings its own leading `/`.
    return "file://" + path.resolve().as_posix()


# --------------------------------------------------------------------------- build

def find_skia_license(out_dir: Path, work: Path) -> Path | None:
    """Skia's BSD licence must ship inside every archive (rust-skia's LICENSE_SKIA)."""
    if (out_dir / "LICENSE_SKIA").is_file():  # installed from an archive
        return out_dir / "LICENSE_SKIA"
    roots = [out_dir, out_dir.parent]
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    roots += sorted((cargo_home / "registry" / "src").glob("*/skia-bindings-*"))
    for root in roots:
        direct = root / "skia" / "LICENSE"
        if direct.is_file():
            return direct
    for root in roots:
        for path in root.rglob("LICENSE"):
            if path.parent.name == "skia" and path.is_file():
                return path
    # Last resort: the licence at the exact rust-skia/skia tag skia-bindings pins in its
    # `[package.metadata] skia = "..."`.
    meta = run(["cargo", "metadata", "--format-version", "1", "--locked"],
               cwd=REPO_ROOT, capture_output=True, text=True)
    if meta.returncode != 0:
        return None
    tag = next((p.get("metadata", {}).get("skia") for p in json.loads(meta.stdout)["packages"]
                if p["name"] in (BINDINGS_PACKAGE, "skia-bindings")), None)
    if not tag:
        return None
    url = f"https://raw.githubusercontent.com/rust-skia/skia/{tag}/LICENSE"
    dest = work / "LICENSE_SKIA"
    try:
        with urllib.request.urlopen(url, timeout=60) as resp:
            dest.write_bytes(resp.read())
    except OSError as exc:
        log(f"could not download {url}: {exc}")
        return None
    log(f"LICENSE_SKIA from {url}")
    return dest


def cmd_build(args: argparse.Namespace) -> None:
    features = [f for f in args.features.split(",") if f]
    work = Path(args.work).resolve()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    crate = make_probe_crate(work, args.skia_safe, features)
    target_dir = work / "target-build"

    # Point the download at a path that cannot exist so the build script (a) prints
    # the key it wants and (b) falls back to building Skia from source. `--binaries-url`
    # overrides this for local tests of the packaging path.
    url = args.binaries_url or file_url(work / "no-such-archive" / "skia-binaries-{key}.tar.gz")
    cargo_build(crate, args.target, target_dir, {"SKIA_BINARIES_URL": url, **SKIA_BUILD_PROFILE_ENV})

    text, output_path = build_script_output(target_dir, args.target)
    m = TRY_RE.search(text)
    if not m:
        die(f"build script never printed its binaries key ({output_path})")
    tag, key = m.group(1), m.group(2)
    if args.target not in key:
        die(f"key {key!r} does not name target {args.target}")
    if args.predicted_key and args.predicted_key != key:
        log(f"WARNING: plan predicted key {args.predicted_key} but the build script "
            f"asked for {key}; update NON_KEY_FEATURES so `plan` skips correctly")

    package(text, output_path, tag, key, work, out, msvc=args.target.endswith("-msvc"))


def package(text: str, output_path: Path, tag: str, key: str, work: Path, out: Path,
            *, msvc: bool, license_path: Path | None = None) -> Path:
    """Pack the libraries a build-script `output` links into `skia-binaries-{key}.tar.gz`."""
    libs, search, plain = [], [], []
    for line in text.splitlines():
        if lm := LINK_LIB_RE.match(line.strip()):
            libs.append(lm.group(1))
        elif pm := LINK_PLAIN_LIB_RE.match(line.strip()):
            plain.append(pm.group(1))
        if sm := LINK_SEARCH_RE.match(line.strip()):
            search.append(Path(sm.group(1)))
    skia_out = next((p for p in search if (p / "bindings.rs").is_file()), None)
    if msvc and skia_out is not None:
        # skia-bindings links its own libraries without `static=` on Windows
        # (rust-skia#354); those are the plain ones built into the output directory.
        libs += [lib for lib in plain if (skia_out / f"{lib}.lib").is_file()]
    if skia_out is None or not libs:
        die(f"could not find the Skia output directory / static libraries in {output_path}")

    # The paragraph extension rebuild must use the definitions from this exact
    # native build. Without them the archive cannot be qualified on platforms
    # that have no pinned release profile.
    files = [(f"{lib}.lib" if msvc else f"lib{lib}.a") for lib in libs] + [
        "bindings.rs", "skia-defines.txt",
    ]
    if (skia_out / "icudtl.dat").is_file():
        files.append("icudtl.dat")
    missing = [f for f in files if not (skia_out / f).is_file()]
    if missing:
        die(f"missing from {skia_out}: {missing}")
    license_path = license_path or find_skia_license(skia_out, work)
    if license_path is None:
        die("could not locate Skia's LICENSE to ship as LICENSE_SKIA")

    archive = out / f"skia-binaries-{key}.tar.gz"
    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp) / ARCHIVE_DIR
        stage.mkdir()
        for f in files:
            shutil.copy2(skia_out / f, stage / f)
        shutil.copy2(license_path, stage / "LICENSE_SKIA")
        (stage / "key.txt").write_text(key, encoding="utf-8")
        (stage / "tag.txt").write_text(tag, encoding="utf-8")
        with tarfile.open(archive, "w:gz") as tar:
            tar.add(stage, arcname=ARCHIVE_DIR)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    (out / f"{archive.name}.sha256").write_text(f"{digest}  {archive.name}\n", encoding="utf-8")
    log(f"packaged {archive.name} ({archive.stat().st_size / 1e6:.1f} MB, "
        f"{len(files) + 3} files: {', '.join(files)})")
    print(archive)
    return archive


# ---------------------------------------------------------------- build-source

# The Skia commit rust-skia a94a0ae pins (its skia-bindings/skia submodule).
M158_SKIA_COMMIT = "b1265d0e67d5c7012be712a1758ef4268468a886"


def make_vendored_probe_crate(work: Path, vendor: Path, features: list[str]) -> Path:
    """Like `make_probe_crate`, against the vendored crates in `vendor` (path dependencies,
    so no crates.io version and no workspace lockfile apply)."""
    crate = work / "probe"
    (crate / "src").mkdir(parents=True, exist_ok=True)
    # The workspace always enables `embed-icudtl` (a non-key feature): without it
    # the smoke finds no icudtl.dat next to the binary on Windows and ICU fails.
    if "embed-icudtl" not in features:
        features = [*features, "embed-icudtl"]
    feat_list = ", ".join(json.dumps(f) for f in features)
    (crate / "Cargo.toml").write_text(
        "[package]\n"
        'name = "openapp-skia-prebuilt-probe"\n'
        'version = "0.0.0"\n'
        'edition = "2021"\n'
        "publish = false\n\n"
        "[workspace]\n\n"
        "[dependencies]\n"
        f"skia-safe = {{ package = {json.dumps(vendored_package_name(vendor / 'skia-safe'))}, "
        f"path = {json.dumps(str(vendor / 'skia-safe'))}, default-features = false, "
        f"features = [{feat_list}] }}\n",
        encoding="utf-8",
    )
    (crate / "src" / "main.rs").write_text(SMOKE_MAIN.lstrip(), encoding="utf-8")
    toolchain = REPO_ROOT / "rust-toolchain.toml"
    if toolchain.exists():
        shutil.copy2(toolchain, crate / "rust-toolchain.toml")
    return crate


def patched_skia_tree(source: Path, patches: Path, work: Path) -> Path:
    """A copy of the pinned Skia source with OpenApp's patch series applied in order.
    `source` must be rust-skia/skia at M158_SKIA_COMMIT with its third-party
    dependencies synced (an offline build fetches nothing)."""
    tree = work / "skia"
    if tree.exists():
        shutil.rmtree(tree)
    log(f"copying Skia source from {source}")
    shutil.copytree(source, tree, symlinks=True, ignore=shutil.ignore_patterns("out", ".git"))
    env = {**os.environ, "GIT_CEILING_DIRECTORIES": str(work)}
    for patch in sorted(patches.glob("*.patch")):
        rc = run(["git", "apply", "-p1", str(patch)], cwd=tree, env=env).returncode
        if rc != 0:
            die(f"{patch.name} does not apply to {source}")
        log(f"applied {patch.name}")
    return tree


def probe_key(crate: Path, target: str, env: dict) -> tuple[str, str]:
    """Run the probe build until skia-bindings prints its binaries key, then stop it."""
    log(f"$ cargo build -vv --target {target}  (until the key appears)")
    proc = subprocess.Popen(["cargo", "build", "-vv", "--target", target], cwd=crate, env=env,
                            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    tail: list[str] = []
    try:
        for line in proc.stderr:
            m = TRY_RE.search(line)
            if m:
                return m.group(1), m.group(2)
            tail = (tail + [line])[-60:]
    finally:
        if proc.poll() is None:
            proc.terminate()
        proc.wait()
    die("the key probe never printed its binaries key:\n" + "".join(tail))


def cmd_build_source(args: argparse.Namespace) -> None:
    features = [f for f in args.features.split(",") if f]
    work = Path(args.work).resolve()
    out = Path(args.out).resolve()
    vendor = Path(args.vendor).resolve()
    out.mkdir(parents=True, exist_ok=True)
    crate = make_vendored_probe_crate(work, vendor, features)
    target_dir = work / "target-build"

    # Pass 1: the key. Without SKIA_SOURCE_DIR the build script asks the binary cache
    # for its archive and prints the key. Its fallback after the failed download
    # would fetch Skia's source into the vendored crate, so the probe stops cargo
    # as soon as the key appears (`-vv` streams build-script output).
    env = {**os.environ, "CARGO_TARGET_DIR": str(target_dir),
           "SKIA_BINARIES_URL": file_url(work / "no-such-archive" / "skia-binaries-{key}.tar.gz")}
    env.pop("SKIA_SOURCE_DIR", None)
    tag, key = probe_key(crate, args.target, env)
    if args.target not in key:
        die(f"key {key!r} does not name target {args.target}")
    log(f"archive key {tag}/{key}")

    # Pass 2: the offline build from the patched tree.
    tree = patched_skia_tree(Path(args.skia_source).resolve(), Path(args.skia_patches).resolve(), work)
    build_env = {"SKIA_SOURCE_DIR": str(tree),
                 "SKIA_BINARIES_URL": file_url(work / "no-such-archive" / "skia-binaries-{key}.tar.gz"),
                 **SKIA_BUILD_PROFILE_ENV}
    for name in ("SKIA_NINJA_COMMAND", "CURL_HOME"):
        if os.environ.get(name):
            build_env[name] = os.environ[name]
    if any(f == "wgpu" or f.startswith("wgpu-") for f in features):
        # Skia's Dawn backend compiles against headers generated from Dawn at the revision
        # skia-bindings pins; the vendored build support downloads it on this opt-in.
        build_env["SKIA_DAWN_DOWNLOAD"] = "1"
    full_env = {**os.environ, "CARGO_TARGET_DIR": str(target_dir), **build_env}
    rc = run(["cargo", "build", "--target", args.target], cwd=crate, env=full_env).returncode
    if rc != 0:
        die(f"offline Skia build failed for {args.target} (exit {rc})")
    text, output_path = build_script_output(target_dir, args.target)
    if "STARTING OFFLINE BUILD" not in text:
        die(f"{output_path}: the build did not build Skia from {tree}")
    if not args.target.endswith("-msvc") and re.search(r'^Skia args: .*"-O0"', text, re.M):
        die(f"{output_path}: Skia was configured with -O0")
    archive = package(text, output_path, tag, key, work, out, msvc=args.target.endswith("-msvc"),
                      license_path=tree / "LICENSE")
    receipt = {
        "key": key,
        "tag": tag,
        "features": features,
        "rust_skia_vendor": str(vendor.relative_to(REPO_ROOT)) if vendor.is_relative_to(REPO_ROOT) else str(vendor),
        "skia_commit": M158_SKIA_COMMIT,
        "skia_patches": [
            {"name": p.name, "sha256": hashlib.sha256(p.read_bytes()).hexdigest()}
            for p in sorted(Path(args.skia_patches).glob("*.patch"))
        ],
        "archive_sha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
    }
    (out / f"{archive.name}.source-build.json").write_text(json.dumps(receipt, indent=2) + "\n",
                                                           encoding="utf-8")


# -------------------------------------------------------------------------- verify

def archive_metadata(archive: Path, target: str) -> dict:
    """Inspect without extracting. Definitions must come from the native build."""
    required = ["key.txt", "tag.txt", "bindings.rs", "skia-defines.txt", "LICENSE_SKIA"]
    with tarfile.open(archive, "r:gz") as tar:
        payloads = {}
        for name in required:
            try:
                member = tar.getmember(f"{ARCHIVE_DIR}/{name}")
            except KeyError:
                die(f"{archive.name}: missing required file {name}")
            if not member.isfile() or not member.size:
                die(f"{archive.name}: missing/empty regular file {name}")
            payloads[name] = tar.extractfile(member).read()
        key = payloads["key.txt"].decode().strip()
        if target not in key or archive.name != f"skia-binaries-{key}.tar.gz":
            die(f"{archive.name}: key/target mismatch: {key}")
        defines = payloads["skia-defines.txt"].decode().split()
        if not defines or any(not item.startswith("-D") or len(item) <= 2 for item in defines):
            die(f"{archive.name}: invalid native definitions")
    return {"key": key, "target": target,
            "archive_sha256": hashlib.sha256(archive.read_bytes()).hexdigest(),
            "definitions_sha256": hashlib.sha256(payloads["skia-defines.txt"]).hexdigest()}


def cmd_verify(args: argparse.Namespace) -> None:
    archive = Path(args.archive).resolve()
    if archive.is_dir():  # CI passes the dist directory; exactly one archive must be in it
        found = sorted(archive.glob("skia-binaries-*.tar.gz"))
        if len(found) != 1:
            die(f"expected one skia-binaries-*.tar.gz in {archive}, found {len(found)}")
        archive = found[0]
    if not archive.is_file():
        die(f"no archive at {archive}")
    metadata = archive_metadata(archive, args.target)
    features = [f for f in args.features.split(",") if f]
    work = Path(args.work).resolve()
    crate = make_probe_crate(work / "qualified", args.skia_safe, features, qualified=True)
    # Never accept cached output from another archive or an upstream-only probe.
    target_dir = Path(tempfile.mkdtemp(prefix="target-verify-", dir=work))
    cargo_build(crate, args.target, target_dir, {"SKIA_BINARIES_URL": file_url(archive)})

    text, output_path = build_script_output(target_dir, args.target)
    if "DOWNLOAD AND INSTALL SUCCEEDED" not in text:
        die(f"the build script did not install {archive.name} ({output_path}) — "
            "the key or the archive layout does not match")
    log(f"skia-bindings installed {archive.name}")

    if args.target != host_triple():
        die(f"{args.target} is not the host; qualification requires executing the smoke")
    exe = target_dir / args.target / "debug" / "openapp-skia-prebuilt-probe"
    if args.target.endswith("-windows-msvc"):
        exe = exe.with_suffix(".exe")
    rc = run([str(exe)]).returncode
    if rc != 0:
        die(f"smoke binary failed (exit {rc})")
    metadata["qualification"] = "openapp-patched-paragraph-v1"
    metadata["features"] = features
    (archive.parent / (archive.name + QUALIFICATION_SUFFIX)).write_text(
        json.dumps(metadata, indent=2) + "\n", encoding="utf-8")


# --------------------------------------------------------------------------- fetch

def github_request(url: str, accept: str) -> urllib.request.Request:
    """A GitHub request. Public releases need no credentials; a token in GH_TOKEN or
    GITHUB_TOKEN (a CI job reading a private repository) is sent to the API host
    only, never along a redirect to the asset storage."""
    req = urllib.request.Request(url, headers={"Accept": accept, "User-Agent": "openapp-skia-prebuilt"})
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token:
        req.add_unredirected_header("Authorization", f"Bearer {token}")
    return req


def download_release_assets(repo: str, tag: str, pattern: re.Pattern[str], dest: Path) -> list[str]:
    """Download every asset of release `tag` in `repo` whose name matches `pattern`
    into `dest` over HTTPS; returns the downloaded names."""
    url = f"{GITHUB_API}/repos/{repo}/releases/tags/{tag}"
    try:
        with urllib.request.urlopen(github_request(url, "application/vnd.github+json"), timeout=60) as resp:
            release = json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        if exc.code == 404:
            die(f"release {tag} not found in {repo} ({url}): the release is not published, or the "
                "repository is not public (set GH_TOKEN to read a private one, or pass --repo)")
        die(f"GET {url} failed: HTTP {exc.code} {exc.reason}")
    except OSError as exc:
        die(f"GET {url} failed: {exc}")
    names = []
    for asset in release.get("assets", []):
        name = asset["name"]
        if not pattern.fullmatch(name):
            continue
        part = dest / (name + ".part")
        try:
            with urllib.request.urlopen(github_request(asset["url"], "application/octet-stream"),
                                        timeout=600) as resp, open(part, "wb") as out:
                shutil.copyfileobj(resp, out)
        except OSError as exc:
            part.unlink(missing_ok=True)
            die(f"download of {name} from {repo} release {tag} failed: {exc}")
        part.replace(dest / name)
        names.append(name)
    return names


def cmd_fetch(args: argparse.Namespace) -> None:
    version = lock_version(BINDINGS_PACKAGE)
    tag = args.tag or f"skia-binaries-{version}"
    triple = args.target or host_triple()
    dest = Path(args.dest or Path.home() / ".cache" / "openapp-skia" / tag).resolve()
    dest.mkdir(parents=True, exist_ok=True)
    # The archive and its qualification receipt (`<archive>.qualified-v1.json`) travel together.
    pattern = re.compile(
        rf"skia-binaries-.*-{re.escape(triple)}.*\.tar\.gz(?:{re.escape(QUALIFICATION_SUFFIX)})?")
    downloaded = download_release_assets(args.repo, tag, pattern, dest)
    got = sorted(name for name in downloaded if name.endswith(".tar.gz"))
    if not got:
        die(f"release {tag} of {args.repo} has no archive for {triple}")
    for name in got:
        receipt = dest / (name + QUALIFICATION_SUFFIX)
        if not receipt.is_file():
            die(f"{name} has no OpenApp qualification; rebuild with skia-binaries --force")
        qualified = json.loads(receipt.read_text())
        metadata = archive_metadata(dest / name, triple)
        if qualified.get("qualification") != "openapp-patched-paragraph-v1" or any(
            qualified.get(key) != value for key, value in metadata.items()
        ):
            die(f"{name}: qualification does not match this archive")
    log(f"downloaded {', '.join(got)} to {dest}")
    line = "SKIA_BINARIES_URL=" + file_url(dest / "skia-binaries-{key}.tar.gz")
    if args.github_env:
        with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as fh:
            fh.write(line + "\n")
    print(line)


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = p.add_subparsers(dest="cmd", required=True)

    sp = sub.add_parser("plan")
    sp.add_argument("--targets", default=",".join(RUNNERS))
    sp.add_argument("--repo", help="owner/name; skip targets whose asset is already published")
    sp.add_argument("--force", action="store_true", help="rebuild even if published")
    sp.set_defaults(func=cmd_plan)

    for name, func in (("build", cmd_build), ("verify", cmd_verify)):
        sp = sub.add_parser(name)
        sp.add_argument("--target", required=True)
        sp.add_argument("--features", required=True, help="comma-separated skia-bindings features")
        sp.add_argument("--skia-safe", required=True, help="exact skia-safe version (Cargo.lock)")
        sp.add_argument("--work", required=True, help="scratch directory for the probe crate")
        if name == "build":
            sp.add_argument("--out", required=True, help="directory for the archive")
            sp.add_argument("--predicted-key", default="")
            sp.add_argument("--binaries-url", help="testing only: install this archive "
                            "instead of building from source")
        else:
            sp.add_argument("--archive", required=True, help="the archive, or a directory holding exactly one")
        sp.set_defaults(func=func)

    sp = sub.add_parser("build-source", help="build Skia from a patched source tree against "
                        "a vendored rust-skia and package the archive")
    sp.add_argument("--target", required=True)
    sp.add_argument("--features", required=True, help="comma-separated skia-bindings features")
    sp.add_argument("--vendor", required=True, help="vendored rust-skia directory "
                    "(holding skia-safe, skia-bindings)")
    sp.add_argument("--skia-source", required=True, help=f"rust-skia/skia at {M158_SKIA_COMMIT} "
                    "with its third-party dependencies synced")
    sp.add_argument("--skia-patches", required=True, help="directory of *.patch, applied in order")
    sp.add_argument("--work", required=True, help="scratch directory (outside any git repository)")
    sp.add_argument("--out", required=True, help="directory for the archive")
    sp.set_defaults(func=cmd_build_source)

    sp = sub.add_parser("fetch")
    sp.add_argument("--repo", default=RELEASE_REPO,
                    help=f"owner/name of the repository whose releases host the archives (default {RELEASE_REPO})")
    sp.add_argument("--tag")
    sp.add_argument("--target", help="default: the host triple")
    sp.add_argument("--dest")
    sp.add_argument("--github-env", action="store_true", help="append to $GITHUB_ENV")
    sp.set_defaults(func=cmd_fetch)

    args = p.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
