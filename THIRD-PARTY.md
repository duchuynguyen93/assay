# Third-party notices

Assay is MIT licensed. It is built on these projects, all used as unmodified dependencies:

| Project | Used for | License |
|---|---|---|
| [GPUI](https://github.com/zed-industries/zed) (through `gpui-kit` / `gpui-pre`) | window and drawing | Apache-2.0 |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | FLAC, ALAC, WAV, AIFF, CAF, MP3, AAC, Vorbis | MPL-2.0 |
| [wavicle](https://crates.io/crates/wavicle) | WavPack | MPL-2.0 |
| [ape-decoder](https://github.com/OMBS-IO/ape-decoder) | Monkey's Audio | MIT or Apache-2.0 |
| [RustFFT](https://github.com/ejmahler/RustFFT), RealFFT | transforms | MIT or Apache-2.0 |
| [SQLite](https://sqlite.org) (compiled in) | remembered results | public domain |
| [rusqlite](https://github.com/rusqlite/rusqlite) | SQLite bindings | MIT |
| [Inter](https://github.com/rsms/inter) | interface font | OFL-1.1 (`crates/app/assets/fonts`) |
| [Lucide](https://lucide.dev) | icons | ISC (`crates/app/assets/icons`) |

The MPEG audio synthesis window constants come from [minimp3](https://github.com/lieff/minimp3) (CC0).

MPL-2.0 components are not modified; their source is on crates.io at the versions in `Cargo.lock`.
All other crates are under MIT, Apache-2.0, BSD, ISC, Zlib or similar permissive terms: run `cargo tree -f "{p} {l}"`.
