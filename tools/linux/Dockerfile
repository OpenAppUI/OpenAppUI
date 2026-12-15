# tools/linux/Dockerfile — a real Linux build-and-test box for a non-Linux host
# (linux-port lbuild-08). Unlike scripts/win_cross_check.sh / mac_cross_check.sh
# (check-only cross builds), this LINKS and RUNS: the same Ubuntu 24.04 and
# packages as the CI `nextest-linux` job, with Xvfb and a headless Weston for the
# windowed tests.
#
#   python3 scripts/skia_prebuilt.py fetch --target x86_64-unknown-linux-gnu --dest skia-cache
#   docker build --platform linux/amd64 -t openapp-linux tools/linux
#   docker run --rm -v "$PWD":/work -v openapp-linux-target:/target \
#       -v "$PWD/skia-cache":/skia:ro \
#       -e SKIA_BINARIES_URL='file:///skia/skia-binaries-{key}.tar.gz' openapp-linux \
#       scripts/with_linux_test_fonts.sh scripts/with_headless_x11.sh \
#       cargo nextest run --workspace --no-fail-fast
#
# The named volume keeps the build across runs; allow at least 25 GB for the
# full workspace cache. Apple Silicon runs this x86_64 image through emulation.
#
# Skia: the image selects no archive. The build links Skia from a prebuilt archive
# whose paragraph definitions it can verify, and there is no from-source fallback.
# rust-skia's published Linux archives omit skia-defines.txt and have no qualified
# paragraph profile here, so the build refuses them. Mount the repository's lean
# archive (scripts/skia_prebuilt.py fetch, as above) read-only and select it with
# SKIA_BINARIES_URL at run time; docs/build/LINUX_BUILD.md has the recipe.
FROM ubuntu:24.04

ARG NEXTEST_VERSION=0.9.146
ARG NEXTEST_SHA256=682c21b777c333e96fd532e114d3a5a894e0729ab88d94c0a9f20f8419695428

ENV DEBIAN_FRONTEND=noninteractive
# Fail a download pipeline on either command's error. Keep the tool installs in
# one layer: VFS builders otherwise duplicate the compiler/font payload per RUN.
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
# Build: compiler, pkg-config, fontconfig/freetype for Skia (clang + ninja + git
# only matter for a from-source Skia). Run: Xvfb, headless Weston, the dlopen'd
# X11/Wayland/xkbcommon libraries, a cursor theme, and the pinned test fonts.
# proxy_ca is optional and never retained in the image. The official nextest
# asset is version-pinned and checked before unpacking. rustup installs no
# toolchain; the mounted checkout's rust-toolchain.toml chooses it on first use.
RUN --mount=type=secret,id=proxy_ca \
    if [ -r /run/secrets/proxy_ca ]; then export CURL_CA_BUNDLE=/run/secrets/proxy_ca; fi \
    && apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates curl git build-essential pkg-config \
        libfontconfig1-dev libfreetype-dev clang ninja-build python3 \
        xvfb xauth openbox x11-utils x11-apps x11-xkb-utils xdotool weston dbus ripgrep mesa-vulkan-drivers vulkan-tools vulkan-validationlayers \
        libxkbcommon0 libxkbcommon-x11-0 libxcursor1 libxi6 libxrandr2 libx11-xcb1 \
        libwayland-client0 libwayland-cursor0 adwaita-icon-theme \
        fonts-dejavu-core fonts-liberation2 fonts-noto-core fonts-noto-mono \
        fonts-noto-cjk fonts-noto-color-emoji hunspell-en-us xclip \
    && rm -rf /var/lib/apt/lists/* \
    && curl -sSfL -o /tmp/rustup-init \
        https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init \
    && chmod +x /tmp/rustup-init \
    && /tmp/rustup-init -y --profile minimal --default-toolchain none \
    && rm /tmp/rustup-init \
    && curl -LsSf -o /tmp/nextest.tar.gz \
        "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-${NEXTEST_VERSION}/cargo-nextest-${NEXTEST_VERSION}-x86_64-unknown-linux-gnu.tar.gz" \
    && echo "${NEXTEST_SHA256}  /tmp/nextest.tar.gz" | sha256sum --check \
    && tar zxf /tmp/nextest.tar.gz -C /root/.cargo/bin \
    && rm /tmp/nextest.tar.gz
ENV PATH=/root/.cargo/bin:$PATH

# The CI job's Linux build settings (.github/actions/setup-rust): no debuginfo
# with a non-incremental build.
ENV CARGO_TARGET_DIR=/target \
    CARGO_INCREMENTAL=0 \
    CARGO_PROFILE_DEV_DEBUG=0 \
    CARGO_PROFILE_TEST_DEBUG=0 \
    CARGO_PROFILE_DEV_STRIP=debuginfo \
    CARGO_PROFILE_TEST_STRIP=debuginfo

WORKDIR /work
