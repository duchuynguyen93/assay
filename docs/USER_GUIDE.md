# Assay user guide

Checked against Assay **0.2.1**. Assay tells you whether a "lossless" file (FLAC, ALAC, WAV...) was
MP3, AAC or Vorbis before someone saved it as lossless. It only reads your music files.

## Install

Download from [Releases](https://github.com/duchuynguyen93/assay/releases/latest):

| System | File |
|---|---|
| Windows 10/11 (x64), installer | `Assay-x.y.z-setup.exe` |
| Windows, portable | `Assay-x.y.z-windows-portable.zip` |
| macOS 12+ | `Assay-x.y.z-macos.dmg` (a `.zip` is also published) |
| Linux x64 | `Assay-x.y.z-x86_64.AppImage`, `Assay-x.y.z-amd64.deb`, `Assay-x.y.z-linux-x86_64.tar.gz` |

The builds are not signed with a paid certificate.

- **Windows:** run the setup file. If SmartScreen appears, click **More info → Run anyway**. The
  installer works for your user only and needs no administrator rights. It offers two optional boxes:
  a desktop shortcut, and **Add "Check with Assay" to the right-click menu of folders and audio
  files**.
- **macOS:** open the DMG and drag Assay into **Applications**. Open it once, then go to
  System Settings → Privacy & Security → **Open Anyway**.
- **Linux AppImage:** `chmod +x Assay-*.AppImage`, then run it. A Vulkan driver is needed.

## First scan

1. Click **Add folder…** (Ctrl+O, Cmd+O on macOS) or **Add files…**, or drop folders and files on the
   window. Scanning starts at once.
2. Before adding, you can pick **Quick** (reads a short stretch of each file) or **Deep** (reads more
   and checks both channels, slower).
3. Watch the progress in the toolbar. **Stop** halts the scan; **Continue scan** picks up the files
   that were skipped.

Extensions picked up: `flac m4a mp4 alac wav aif aiff aifc caf ape wv mp3 aac ogg oga`. Hidden
files and folders (names starting with a dot) inside a scanned folder are skipped.

The interface is in Vietnamese if your system language is Vietnamese, otherwise in English. Change it
with the **…** button → **Language** (VI / EN). **Theme** (Auto / Dark / Light) is in the same menu.

## Reading the results

| Result | Meaning |
|---|---|
| Fake lossless | The audio came out of an MP3, AAC or Vorbis decoder |
| Upscaled | Hi-res in name only (16 bits inside a 24-bit file, or a 96/192 kHz file that stops where a 44.1/48 kHz source would) |
| Suspect | A hint, not proof |
| Clean | No trace of lossy coding found. This is not proof of where the file came from |
| Lossy format | The file itself is lossy, so there is nothing to verify |
| Unknown | Too quiet or too short to judge |

- The chips above the list filter by result: **All, Fake, Upscaled, Suspect, Clean, Lossy,
  Errors / Unknown**.
- The box **Filter by name** narrows the list. The sort button switches between **List order** and
  **Worst first**.
- Select a file to see the verdict sentence, a confidence line, the evidence cards (**Frame grid,
  Cutoff, Bit depth, Sample rate**), the spectrogram and the average spectrum. Move the pointer over
  the spectrogram to read time, frequency and level.
- **Check this file deeply** runs the Deep check on one file.
- **Show in Explorer** (Finder on macOS, file manager on Linux) reveals the file.
- **Remove from list** and **Clear list** never delete or change files.
- Drag the divider between the list and the details to resize them.

## Export

**Export CSV** writes one row per finished file, with the columns
`file, folder, verdict, codec, sample_rate, bits, seconds, cutoff_hz, evidence, grid_score`.

## Keyboard

| Key | Action |
|---|---|
| Up / Down | previous / next file |
| Page Up / Page Down | move 10 files |
| Home / End | first / last file |
| Ctrl+F (Cmd+F) | go to the name filter |
| Esc | clear the name filter |
| Delete or Backspace | remove the selected row from the list (list focused) |
| Ctrl+O (Cmd+O) | add folder |
| Ctrl+Q (Cmd+Q) | quit |
| Cmd+M, Cmd+W | minimise, close window (macOS only) |

## Command line

```
assay-cli [--deep] [--csv result.csv] <files or folders>
```

`assay-cli` is in the Windows portable zip, in the `.deb` and `.tar.gz`, and inside the macOS app at
`Assay.app/Contents/MacOS/assay-cli`. The Windows installer does not include it.

## Where your data is

| | Results (`results.db`) | Settings (`settings.json`) |
|---|---|---|
| Windows | `%LOCALAPPDATA%\Assay` | `%APPDATA%\assay` |
| macOS | `~/Library/Application Support/Assay` | the same folder (macOS ignores the case on default disks) |
| Linux | `~/.local/share/Assay` | `~/.config/assay` |

`results.db` holds file paths, sizes, modification times, results and the current list. It holds no
audio. Assay does not write a log file.

With **Remember scan results** on (the default, in the **…** menu), the list comes back when you
reopen Assay, and only new or changed files are checked again. A button such as
**Check 1 file again** appears when files have changed. **Forget all remembered results** deletes the
saved results and keeps the list on screen. Turning **Remember scan results** off deletes what was
saved.

## Updates

Assay asks GitHub for a new version at most once a day. Turn this off with **…** →
**Check for updates automatically**; **Check for updates** checks now. When a version is available,
click **Update**, then **Restart and update**. The download is checked against its SHA-256.

Self-update works for the Windows installer version, the macOS app and the AppImage. The portable
zip, `.deb` and `.tar.gz` show **Open download page** instead.

## Uninstall

- **Windows:** uninstall Assay from Windows Settings → Apps. The right-click entry is removed too.
- **macOS:** move Assay from Applications to the Trash.
- **Linux:** delete the AppImage or the extracted folder, or remove the `assay` package
  (`sudo apt remove assay`).

`results.db` and `settings.json` are **not** deleted. To remove them, delete the folders above while
Assay is closed (`results.db` comes with `results.db-wal` and `results.db-shm`).

## Questions and problems

**Does "Fake" prove the file is fake?** It means Assay found the frame-grid trace a lossy decoder
leaves. In the project's tests there were no false "Fake" results on clean files; the test set and
numbers are in [accuracy.md](accuracy.md). It is a measurement, not a certificate.

**What does "Suspect" mean?** Usually a steep cut in the spectrum with no frame grid to prove lossy
coding, or a weak grid trace. Some genuine masters and converters cut at 18-20 kHz. For a weak trace,
use **Check this file deeply**.

**It says Clean, but I know the source was an MP3 or a YouTube download.** Known limits: Opus
(YouTube) leaves no trace this test can see, and audio resampled after lossy coding (for example
44.1 → 48 kHz) loses the grid. Files above 48 kHz are only checked for upsampling and padded bits.
Quick mode looks at a few places in a file, so use the deep check for mixes and compilations.

**"Cannot read" or "Unsupported format".** The file is damaged, unreadable, or in a format Assay does
not decode. Check that it plays elsewhere and that you have permission to read it.

**The window stays black on Linux.** Seen on Ubuntu 22.04 without a graphics card (software Vulkan).
Assay is tested on Ubuntu 24.04. Check that a Vulkan driver is installed.

**The update fails or cannot run.** The banner says why, and the current version keeps working. On
macOS, if Assay runs from the DMG or a temporary location, drag it into Applications and open it
again. Otherwise download the new version from Releases.

**Windows setup says Assay is still running.** Close every Assay window, then click **Retry**.
