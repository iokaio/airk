# AIRK screen gallery generator

This directory maintains the [AIRK 1.9 public screen gallery](../../docs/design/screens/README.md). The master list supplies the original screen numbers, host names, states, order and significant changes. The reviewed fingerprint table identifies the image bytes allowed for each slot. The tools use Python 3's standard library. Windows PowerShell 5.1 and a locally installed English OCR language pack are needed only for a new privacy review.

## Rebuild a checkout

Run these commands from the repository root. The published master and PNGs are sufficient to regenerate and verify all pages. Existing PNGs that match the approved publication fingerprints keep their bytes.

```console
python -B scripts/design-screens/gallery.py build docs/design/screens/screens.md
python -B scripts/design-screens/gallery.py verify
```

The output is `docs/design/screens/`. The generator writes both Markdown lists, the landing page, five surface pages, a significant-changes page, the privacy review and the README. It checks every PNG fingerprint, page link and HTML anchor. It rejects unexpected files in the output directory. Gallery pages open from disk without a server or external assets.

## Rebuild from the original design master

Supply the private design master as the positional input. For images that required a recapture, supply a private JSON object mapping each image key to its replacement file. A key is formed from the surface, the original screen number and the variant, for example `Host/N10/dark-panel` or `Host/C15/light-120-columns`. The original master used for this edition has SHA-256 `9e54ac79f8bf8629ff2eedbae9c3bc62bea9b26c23af4d4e6093935397438fa0`.

```console
python -B scripts/design-screens/gallery.py build path/to/master.md --replacements path/to/replacements.json
```

`gallery.py plan path/to/master.md` prints the output files for ownership and storage preflight. The 1.9 edition expects 403 numbered states, four images per state, 60 fixture-only Admin states, and 70 significant changes. Screen labels come from the master. Directory names use lowercase slugs and preserve letter suffixes. Console variants use column widths.

The lossless PNG step validates chunk checksums, combines IDAT chunks, and tries level-nine DEFLATE. It retains the smaller stream and verifies the inflated samples and rendering chunks. Text, date and EXIF metadata are dropped. The approved fingerprints were made with Python 3.13.7 and zlib 1.3.1. A different compressor may emit different bytes for the same pixels. The distributed optimized files also work as inputs.

## Review new or replacement images

Keep capture paths, raw OCR text and review working files in a private directory. The approved public manifest contains fingerprints, byte counts, match categories, review decisions and replacement commit IDs. The OCR search accepts local account, host and additional private names without writing those names into the public report.

1. Create a private queue from the original master. Run offline OCR on every entry. The scanner compares native and double-size renderings and stores the text bounds for visual inspection. A Windows worker may partition a queue using `-Shard 0 -Shards 4` through `-Shard 3 -Shards 4`, with a different new output file for each partition.
2. Compare the queue with every OCR partition using `privacy.py`. It rejects missing scans, duplicate entries and changed source bytes. Review the flagged text in context. Check terminal chrome, native input fields, dimmed modal backgrounds and long paths visually as well. A clean OCR search alone does not establish that a frame is safe.
3. Request new captures with fictional paths for real local data. If a recapture cannot be made, replace the sensitive pixels with a visible labeled bar and retain that decision. Scan and inspect the exact replacement bytes. Use the same queue format for replacements, with the original image key. Provide all replacement scan results as one JSON object keyed by image key.
4. Make a private decision for each reviewed image. Each decision includes `original_sha`, `accepted_sha`, `action` (`retained`, `recaptured` or `redacted`), a public `reason`, and `source` identifying the replacement's provenance. Optional `visual_flags` identify matches found during visual inspection. The public reason must omit the private value.
5. Freeze the fingerprints, generate, then run the repository and whitespace checks. Review any changed screen labels and new images before committing. Only the reviewed publication files belong in Git.

```console
python -B scripts/design-screens/gallery.py inventory path/to/master.md private/queue.json
powershell.exe -NoProfile -File scripts/design-screens/ocr.ps1 -Queue private/queue.json -Output private/ocr.jsonl
python -B scripts/design-screens/privacy.py private/queue.json private/scan.json private/ocr.jsonl --private-term "additional local alias"
python -B scripts/design-screens/freeze_review.py path/to/master.md private/scan.json private/decisions.json scripts/design-screens/approved-images.tsv --replacements private/replacements.json --rescan private/replacement-scan.json
```

The public [privacy review](../../docs/design/screens/privacy-review.md) lists the disposition of every matching image and companion replacement. The raw OCR records stay private.

## AIRK 1.10 proposal

[The 1.10 gallery](../../docs/drastically-simplify/README.md) is separate from the 1.9 screenshot inventory. `trim.py` draws synthetic views of setup, migration, freshness, the Payments investigation, Payouts location selection, agent setup and the optional skill collection. The eight `usage` studies use synthetic agent totals and separate folder counts. Render them with `-Views usage-dark,usage,usage-narrow-dark,usage-empty,usage-folder,usage-error-dark,usage-unused-dark,usage-partial`. The skill studies cover all eleven proposed names, a single installation review, preservation of edits, a guide without installation and a repeat CLI request. The two `pilot-` views illustrate possible later workflows. It reads no user data. The checked Windows renderer writes the matching SVG and PNG pairs in `docs/drastically-simplify/`. Maintain [the plan](../../docs/drastically-simplify.md), its linked specifications and the [gallery index](../../docs/drastically-simplify/README.md) separately. Keep the SVG and PNG names stable for existing links. Add new views to `VIEWS` and link both files from the gallery.

Use PowerShell 7, Python 3, Segoe UI and Consolas, and ImageMagick 7 with the RSVG delegate. Follow [checked Windows execution](../../CONTRIBUTING.md#checked-windows-execution) first. From the repository root with the verified human SID in `$sid`, list all names, redraw a selection, or omit `-Views` to regenerate all pairs.

```powershell
python -B scripts/design-screens/trim.py --list
./scripts/design-screens/render-trim.ps1 -ExpectedSid $sid -Views browser-overview,workbench-overview,browser-changes,shortcut,migration,console-brief
./scripts/design-screens/render-trim.ps1 -ExpectedSid $sid
```

The renderer replaces the named studies, audits output ownership and checks 2160 × 1440 dimensions. Review the rendered text in both themes after changes. Text placement can vary with installed fonts and the SVG renderer.
