/* Freestanding stub of the Apple SDK's <TargetConditionals.h> for the
 * check-only macOS cross-check (scripts/mac_cross_check.sh; see README.md).
 * `ring`'s C sources include it to tell macOS from iOS; the answer here is
 * "macOS on arm64". Never used for a real build. */
#ifndef OPENAPP_STUB_TARGETCONDITIONALS_H
#define OPENAPP_STUB_TARGETCONDITIONALS_H
#define TARGET_OS_MAC 1
#define TARGET_OS_OSX 1
#define TARGET_OS_IPHONE 0
#define TARGET_OS_IOS 0
#define TARGET_OS_TV 0
#define TARGET_OS_WATCH 0
#define TARGET_OS_VISION 0
#define TARGET_OS_MACCATALYST 0
#define TARGET_OS_SIMULATOR 0
#define TARGET_OS_EMBEDDED 0
#define TARGET_CPU_ARM64 1
#define TARGET_CPU_X86_64 0
#endif
