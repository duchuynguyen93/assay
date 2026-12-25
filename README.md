# Assay

Is that FLAC really lossless? Assay scans a music folder and finds files that were MP3 or AAC before
someone saved them as FLAC, ALAC or WAV. It also shows the spectrogram and the evidence for each file.

Windows, macOS, Linux. Free, MIT. Nothing is uploaded, and your music files are only read.

**[User guide](docs/USER_GUIDE.md)**

![Assay](docs/images/assay-dark.png)

## Download

Get the latest version from [Releases](https://github.com/duchuynguyen93/assay/releases/latest).

| System | File |
|---|---|
| Windows 10/11 (x64) | `Assay-x.y.z-setup.exe`, or the portable zip |
| macOS 12+ (Apple silicon and Intel) | `Assay-x.y.z-macos.dmg` |
| Linux x64 | `.AppImage`, `.deb` or `.tar.gz` |

The apps are not signed with a paid certificate, so the first start needs one extra step:

- **macOS**: open Assay once, then System Settings → Privacy & Security → **Open Anyway**.
- **Windows**: in the SmartScreen window, **More info → Run anyway**.
- **Linux AppImage**: `chmod +x Assay-*.AppImage`. A Vulkan driver is needed.
  Tested on Ubuntu 24.04. On 22.04 without a graphics card (software Vulkan) the window stays black.

Assay asks GitHub for a new version at most once a day (you can turn this off) and updates itself when
you click **Update**: the Windows installer version, the macOS app and the AppImage. Other packages
open the download page.

## What it checks

1. **Frame grid.** MP3, AAC and Vorbis store music in fixed frames. Decoding leaves a trace at exactly
   one frame position, and real recordings have none. This finds 320 kbps files that look perfect
   in a spectrogram.
2. **Fake hi-res.** 24-bit files that only use 16 bits, and 96/192 kHz files that stop where a 44.1 or
   48 kHz source would.
3. **Cutoff.** A steep shelf in the spectrum. Alone it only means "suspect".

| Result | Meaning |
|---|---|
| Fake | The audio came out of an MP3, AAC or Vorbis decoder |
| Upscaled | Hi-res in name only |
| Suspect | A hint, but no proof |
| Clean | No trace of lossy coding found (this is not a proof of origin) |
| Lossy | The file itself is MP3, AAC... |

In our tests every MP3 up to 320 kbps and AAC up to 320 kbps in the main set was found, with no false
"Fake" on clean files. Numbers, method and the known limits (Opus and resampled files cannot be
recognised): [docs/accuracy.md](docs/accuracy.md).

Reads FLAC, ALAC, WAV, AIFF, CAF, Monkey's Audio (APE), WavPack; also MP3, AAC and Ogg Vorbis for the
spectrogram.

Assay remembers scan results: the list is back when you open it again, and a folder you scanned
before is only checked for new or changed files.

## What Assay stores

A SQLite database, `results.db`, in `%LOCALAPPDATA%\Assay` (Windows),
`~/Library/Application Support/Assay` (macOS) or `~/.local/share/Assay` (Linux). It holds the paths of
the files you checked, their size and modification time, the results, and the current list. No audio.
Nothing leaves your computer.

To delete it: "…" menu, **Forget all remembered results** (keeps the list), turn off **Remember scan
results** (deletes both), or, while Assay is closed, remove `results.db` together with
`results.db-wal` and `results.db-shm` (recent data lives in the `-wal` file). Uninstalling does not
delete them.

## Command line

```
assay-cli [--deep] [--csv result.csv] <files or folders>
```

## Build

Rust 1.99 (pinned in `rust-toolchain.toml`). On Linux install the packages in
`scripts/linux/apt-build.txt` first.

```
cargo run --release -p assay-app
scripts/package-macos.sh     # Assay.app, dmg, zip
scripts/package-linux.sh     # AppImage, deb, tar.gz
```

Windows: build, then compile `installer/assay.iss` with Inno Setup 6. How it works inside:
[docs/plans/v1.md](docs/plans/v1.md). Third-party licences: [THIRD-PARTY.md](THIRD-PARTY.md).

## Tiếng Việt

Assay kiểm tra nhạc lossless là thật hay giả: quét cả thư mục, chỉ ra file từng là MP3/AAC rồi bị đổi
sang FLAC/ALAC/WAV, phát hiện Hi-Res giả, và xem quang phổ từng file. App có tiếng Việt, không tải
nhạc của bạn lên đâu cả.
