#!/usr/bin/env bash
# Run the .deb payload and native print probe against Ubuntu 24.04 libraries.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
output=${1:-"$repo/target/linux-ubuntu-runtime"}
mkdir -p "$output"
output=$(cd "$output" && pwd)
image=${OPENAPP_UBUNTU_IMAGE:-openapp-linux-validation:ubuntu24.04}
package=${OPENAPP_UBUNTU_PACKAGE:-"$repo/target/linux-wave4-package-extracted/usr/bin/hello-window"}
: "${OPENAPP_UBUNTU_PRINT_BINARY:?set to the locally built linux_print_native executable}"
package=$(realpath "$package")
print_binary=$(realpath "$OPENAPP_UBUNTU_PRINT_BINARY")
for binary in "$package" "$print_binary"; do
    if [[ "$binary" != "$repo/"* ]]; then
        echo 'Runtime witnesses must be inside the checkout mounted in the container' >&2
        exit 2
    fi
done
container_package="/workspace/OpenApp/${package#"$repo/"}"
container_print="/workspace/OpenApp/${print_binary#"$repo/"}"
# Explicit local daemon; never redirect through an inherited Docker context.
docker_local() {
    env -u DOCKER_HOST -u DOCKER_CONTEXT -u DOCKER_TLS \
        -u DOCKER_TLS_VERIFY -u DOCKER_CERT_PATH \
        docker --host=unix:///var/run/docker.sock "$@"
}
docker_local build -f packaging/linux/validation.Dockerfile -t "$image" \
    packaging/linux > "$output/image-build.log" 2>&1
docker_local run --rm --network none --user "$(id -u):$(id -g)" \
    --mount "type=bind,src=$repo,dst=/workspace/OpenApp,readonly" \
    --mount "type=bind,src=$output,dst=/evidence" \
    "$image" bash scripts/check_linux_ubuntu_runtime_inside.sh \
    "$container_package" "$container_print" > "$output/runtime.log" 2>&1
rg 'PASS' "$output/runtime.log"
printf 'Ubuntu 24.04 runtime PASS: %s\n' "$output"
