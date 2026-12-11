# OpenAppUI

Website and documentation: [openappui.com](https://openappui.com)

Thank you for learning more about OpenAppUI. Started as a “small side-project” because I wanted a proper Rust UI library, OpenAppUI has since morphed into an ambitious project trying to help streamline software development and decrease developer complexity and time; with cross platform, speed, and reliability as core goals. Instead of being a framework for Rust, OpenAppUI has the wishful goal of creating a framework that is considered on equal footing with more established names in the space for applications.

Targeting specifically desktop applications and in the future complex web applications, OpenAppUI will have significant impacts on the space.

Currently, this framework is best supported on MacOS due to limited testing abilities on other platforms. As time goes on, other platforms will be given more stability, with the goal of being stable and reliable on all three operating systems.

Early next year it is planned to add web support (Release targeted Jan 14 and framework website currently written in the framework).

In early/mid 2027, mobile support will be added to fully support all devices, and a devblog should be expected in the coming months.

## Getting Started

OpenAppUI is available through crates as well as a download here.

## Software Stack

Currently, OpenAppUI is built on a combination of Skia and wgpu. The goal with this stack is to build on the reliability and cross-platform consistency of text rendering offered by Skia, while also allowing wider applications through wgpu. As a rough heuristic, Skia renders what is 2D, while wgpu will render what is 3D and act as the compositor (GPU surface support coming before end of the year). Currently, skia runs through ganesh, though a graphite migration is in progress to support future ambitions.

In addition to Skia and wgpu, winit is used to provide a cross platform event loop, as well as accesskit to deliver accessibility and other platform features, allowing OpenAppUI to expand to other platforms without requiring managing months of edge cases.

For a more detailed guide, please check out the [technical guide](docs/guide.md) (written in ATE, heavily AI assisted).

### Vendored builds

Currently, Skia, Taffy, Accesskit, wgpu, and others are vendored, and all vendored changes have been opened as PRs. For more information, please check out [vendored builds].

## Documentation

- The [technical guide](docs/guide.md) has 23 chapters, from the first window to packaging.
- `cargo doc -p openapp --open` builds the API reference.

## Build and test this repository

```bash
python3 scripts/skia_prebuilt.py fetch
cargo build --workspace
cargo nextest run --workspace
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Apache-2.0. See [LICENSE](LICENSE).
