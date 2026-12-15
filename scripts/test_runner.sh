#!/bin/sh
# Test/bin runner (cargo `target.<triple>.runner`, honoured by nextest too):
# exec the binary through a symlink in a near-empty directory.
#
# CoreFoundation treats a bundle-less executable's directory as its bundle and,
# on the first CoreText call, reads that whole directory twice (looking for
# InfoPlist.strings and .lproj dirs). target/debug/deps has 10k-30k entries, so
# every test process paid ~100 ms before its first glyph. Through a link in
# target/<profile>/testlinks (a few hundred entries) the same call costs 15 ms.
#
# SIP strips DYLD_* from the environment across /bin/sh, which loses the dynamic
# library search path cargo/nextest set for dylib-linked test binaries
# (proc-macro crates' unit tests link libstd dynamically). Rebuild it the way
# cargo does: deps dir, the profile dir, the toolchain's lib + target libdir
# (where libstd-*.dylib actually lives), then the defaults.
bin="$1"; shift
case "$bin" in
  */deps/*)
    deps="${bin%/*}"; prof="${deps%/deps}"
    case "$CARGO" in */bin/cargo) tc="${CARGO%/bin/cargo}" ;; esac
    if [ -z "$tc" ] && [ -n "$RUSTUP_HOME" ] && [ -n "$RUSTUP_TOOLCHAIN" ]; then tc="$RUSTUP_HOME/toolchains/$RUSTUP_TOOLCHAIN"; fi
    if [ -z "$tc" ]; then tc="$(rustc --print sysroot 2>/dev/null)"; fi
    host="$(uname -m | sed s/arm64/aarch64/)-apple-darwin"
    DYLD_FALLBACK_LIBRARY_PATH="$deps:$prof:$tc/lib:$tc/lib/rustlib/$host/lib:$HOME/lib:/usr/local/lib:/usr/lib"; export DYLD_FALLBACK_LIBRARY_PATH
    link="$prof/testlinks/${bin##*/}"
    # Create/replace the link atomically (nextest lists and runs the same binary
    # from several processes at once; `ln -sf` has an unlinked window).
    if [ ! -e "$link" ]; then
      mkdir -p "$prof/testlinks" 2>/dev/null
      tmp="$link.$$"; ln -s "$bin" "$tmp" 2>/dev/null && mv -f "$tmp" "$link" 2>/dev/null; rm -f "$tmp" 2>/dev/null
    fi
    [ -e "$link" ] && exec "$link" "$@"
    ;;
esac
exec "$bin" "$@"
