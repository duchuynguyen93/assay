# Accuracy (v0.1.0, quick mode)

Measured 2026-12-21 with `assay-cli eval`. Verdict "Fake" needs a confirm score of 6.5.

**Transcodes**: 23 tracks from Creative Commons releases on archive.org (rock, electronic, piano, ambient,
orchestral), 40 s each, encoded and decoded again to 16-bit 44.1 kHz.

| Source codec | Files | Found | Lowest score |
|---|---:|---:|---:|
| MP3 320 kbps CBR (LAME) | 23 | 23 | 14.6 |
| MP3 V0 (LAME) | 23 | 23 | 36.6 |
| AAC 128 kbps (ffmpeg) | 23 | 23 | 43.1 |
| AAC 256 kbps (ffmpeg) | 23 | 23 | 27.2 |
| AAC 256 kbps (Apple) | 23 | 23 | 14.2 |
| AAC 320 kbps (Apple) | 23 | 23 | 11.2 |
| Vorbis 192 kbps (ffmpeg) | 23 | 23 | 30.6 |

A second set of 12 s clips (same tracks, also MP3 128-256 and V2, AAC 128 Apple) gave one miss: a quiet
piano piece at AAC 128.

**False alarms**: 154 files made clean by construction (resampled at an odd ratio, which destroys any
frame grid; the set holds duplicates, so about half as many different songs): 0 "Fake", highest score
2.7. The 23 untouched tracks above: 0 "Fake", highest score 2.3.
9 of the 154 are "Suspect" because they really have a shelf below 20.6 kHz.

Two more tracks of the same netlabel set were left out of all numbers: they score above 70 as
delivered and stop at 15.3 and 17.8 kHz, so they were most likely MP3 before they were uploaded.

## Known limits

- **Opus** (YouTube) leaves no grid this test can see: 0 of 46 found.
- **Resampled after lossy coding** (for example MP3 44.1 to 48 kHz): the grid is gone; at most "Suspect".
- **Lossy only in part**: quick mode looks at 3 places. Use the deep check for mixes and compilations.
- Files above 48 kHz are only checked for upsampling and padded bits.
- "Suspect" is not proof: some real masters and converters cut at 18-20 kHz.
