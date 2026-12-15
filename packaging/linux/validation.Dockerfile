# Local oldest-supported-distro acceptance. This image is not shipped to users.
FROM ubuntu:24.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    dbus xvfb openbox sway libvulkan1 mesa-vulkan-drivers libfontconfig1 libfreetype6 \
    libxkbcommon-x11-0 libxcursor1 libxrandr2 libxi6 libx11-xcb1 libwayland-client0 \
    libwayland-cursor0 adwaita-icon-theme fonts-dejavu-core fonts-liberation \
    file binutils && rm -rf /var/lib/apt/lists/*
WORKDIR /workspace/OpenApp
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    ripgrep xauth x11-utils && rm -rf /var/lib/apt/lists/*
# The Ubuntu base image provides this unprivileged UID 1000 account.
USER ubuntu
