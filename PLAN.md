# Hope RE CLI — Implementation Plan

**Upstream** — [HopeArtOrg/hope-re v2.6.3](https://github.com/HopeArtOrg/hope-re/tree/v2.6.3) at [`bbf569c`](https://github.com/HopeArtOrg/hope-re/commit/bbf569c8f58870da69fff5ba8c5bae7e53de6177)

**Status** — Implemented. [All six archives passed native smoke tests](https://github.com/kiensony/hope-re-cli/actions/runs/51407564157) on Linux, macOS and Windows. Both Linux x86-64 packages also ran Noise, Glaze and Nightshade on CPU. CUDA and CoreML acceleration still need hardware testing.

## 1. Objective

Build a standalone, cross-platform Rust CLI named `hope-re` that brings Hope RE's artwork protection and watermarking capabilities to terminal users, shell scripts and automated workflows.

The first release supports the following workflows.

- Noise, Glaze and Nightshade protection.
- Watermark embedding, extraction and verification.
- Explicit ONNX model downloads and validation.
- Single-image and batch-folder processing.
- CPU inference, macOS CoreML and optional CUDA acceleration.

The desktop GUI, Tauri runtime, frontend dependencies, model training and automatic application updates are outside the scope of the first release.

## 2. Architecture

Adapt the existing [Rust backend](https://github.com/HopeArtOrg/hope-re/tree/v2.6.3/src-tauri/src) into an independent Cargo project. Preserve upstream's [MIT license and attribution](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/LICENSE) and record the source revision for future synchronization.

### Structure

```text
hope-re-cli/
├── Cargo.toml
├── Cargo.lock
├── LICENSE
├── README.md
├── PLAN.md
├── src/
│   ├── main.rs
│   ├── lib.rs
│   ├── cli.rs
│   ├── commands/
│   ├── protection/
│   ├── watermark.rs
│   ├── models/
│   ├── image_io.rs
│   ├── batch.rs
│   ├── report.rs
│   ├── progress.rs
│   └── error.rs
├── scripts/
├── licenses/
├── tests/
│   └── fixtures/
└── .github/
    └── workflows/
```

### Technology stack

| Component | Technology |
|---|---|
| Language | Rust 2021, minimum Rust 1.95 |
| Argument parsing | `clap` |
| Image processing | `image`, `ndarray`, `rayon` |
| ONNX inference | `ort`, pinned to upstream's `2.0.0-rc.15` |
| Watermarking | `blind_watermark`, `bitvec` |
| Model downloads | `reqwest`, `tokio`, `sha2` |
| Progress reporting | `indicatif` |
| Error handling | `thiserror`, `anyhow` |
| Structured output | `serde`, `serde_json` |
| Integration testing | `assert_cmd`, `tempfile` |

### Upstream adaptation

| Existing implementation | CLI implementation |
|---|---|
| Tauri commands | Rust functions and CLI handlers |
| `AppHandle` and managed state | Explicit processing context |
| Base64 image transfer | Direct filesystem I/O and image buffers |
| Tauri progress events | Progress callbacks |
| Desktop cancellation | Ctrl+C cancellation |
| Application data directory | Platform-specific CLI cache |
| Frontend settings | Typed command-line arguments |

Keep processing logic independent of argument parsing so it can be tested directly.

## 3. Command-line interface

### Image protection

```bash
hope-re protect artwork.png -o protected.jpg

hope-re protect artwork.png -o protected.png \
  --algorithm glaze \
  --style watercolor \
  --intensity 30

hope-re protect artwork.png -o protected.jpg \
  --algorithm nightshade \
  --target cat

hope-re protect ./artworks -o ./protected \
  --algorithm noise \
  --preset light \
  --recursive
```

| Option | Accepted values | Default |
|---|---|---|
| `--algorithm` | `noise`, `glaze`, `nightshade` | `noise` |
| [`--preset`](PARAMETERS.md#protection-presets) | `preview`, `light`, `balanced`, `strong` | `balanced` |
| `--intensity` | 1–50 | From preset (30 for `balanced`) |
| `--render-quality` | 0, 25, 50, 75, 100 | From preset (75 for `balanced`) |
| `--output-quality` | 1–100 | 92 for JPEG |
| `--style` | abstract, impressionist, cubist, sketch, watercolor | abstract |
| `--target` | dog, cat, car, landscape, person, building, food, abstract | dog |
| `--device` | `auto`, `cpu`, `coreml`, `cuda` | auto |

Apply one preset to the entire input. Let explicit `--intensity` and `--render-quality` values override the corresponding preset defaults in any argument order.

Preserve the [desktop processing defaults](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src/lib/stores/use-protection.svelte.ts) and [algorithm parameter mappings](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/onnx_integration/protection/algorithms.rs). Divide intensity by 100 before passing it to the backend. Accept `--style` only with Glaze and `--target` only with Nightshade.

For single files, infer JPEG or lossless PNG from the output extension. For batches, use JPEG by default and PNG at quality 100. Reject conflicting format and quality settings.

### Watermarking

```bash
hope-re watermark embed artwork.png \
  -o signed.png --text "Artist Name" --seed 12345

hope-re watermark extract signed.png \
  --length 11 --seed 12345

hope-re watermark verify signed.png \
  --expect "Artist Name" --seed 12345
```

- Embed raw UTF-8 text and produce PNG output.
- Report the embedded byte length for subsequent extraction.
- Accept an optional unsigned 64-bit seed.
- For verification, derive the byte length from the expected text and compare the extracted text exactly against it.
- Preserve compatibility with the [upstream watermark implementation](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/blind_watermark/mod.rs), which embeds text without a `HOPE:` prefix.
- Support directory inputs for all watermark commands.

### Model management

```bash
hope-re models status
hope-re models download noise
hope-re models download glaze
hope-re models download nightshade
hope-re models download all
```

- Download models from the pinned [upstream release](https://github.com/HopeArtOrg/hope-re/releases/tag/v2.6.3). Keep the model release version independent of the CLI version.
- Validate file sizes and SHA-256 checksums against the [upstream model manifest](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/onnx_integration/model_downloader.rs).
- Resolve storage from `--models-dir`, then `HOPE_MODELS`, then the operating system's per-user cache directory.
- Download into temporary files and atomically install verified models.
- Fail protection with an actionable error when a required model is missing, invalid or cannot load. Include the matching `models download` command when appropriate.
- Keep protection and watermark commands offline. Only `models download` may fetch models.

Each current model requires approximately 351 MB of storage.

### Automation and batch behavior

Provide `--json`, `--quiet`, `--recursive`, `--overwrite`, `--help` and `--version` where applicable.

- Process directory entries sequentially in stable order, reusing loaded inference sessions.
- Preserve relative directory structure during recursive processing.
- Skip unsupported file extensions during directory discovery.
- Prevent accidental overwrites and reject input/output path collisions.
- Continue processing after individual file failures and report a final summary.
- Send progress and diagnostics to stderr. Emit machine-readable results to stdout when `--json` is enabled.
- Cancel safely on Ctrl+C and remove incomplete outputs.

| Exit code | Meaning |
|---|---|
| `0` | Success |
| `1` | Processing or filesystem failure |
| `2` | Invalid arguments |
| `3` | Model unavailable or invalid |
| `4` | Watermark verification mismatch |
| `5` | Partial batch failure |
| `130` | Interrupted |

## 4. Implementation roadmap

### Phase 1 — Project foundation

- [x] Initialize the Cargo project and dependency lockfile.
- [x] Preserve upstream licensing and document source provenance.
- [x] Implement command parsing, configuration, errors and exit codes.
- [x] Establish formatting, linting and test workflows.

**Milestone** — The CLI builds and exposes complete command help without desktop dependencies.

### Phase 2 — Image I/O and watermarking

- [x] Implement direct PNG, JPEG and WebP input handling.
- [x] Preserve [upstream image limits](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/image_input.rs) of 64 MiB, 16,384 pixels per axis and 33,554,432 total pixels.
- [x] Enforce the watermark limits of 16,777,216 pixels and 1–4,096 UTF-8 bytes, subject to image capacity.
- [x] Adapt watermark embedding and extraction.
- [x] Implement exact-text verification.
- [x] Add safe output writing and overwrite protection.

**Milestone** — Watermark operations work offline and interoperate with desktop-generated images.

### Phase 3 — Model management

- [x] Port the upstream model manifest and integrity checks.
- [x] Implement cache resolution, status reporting and explicit downloads.
- [x] Handle interrupted downloads, concurrent access, Git LFS pointers and corrupt files.
- [x] Initialize ONNX Runtime and reusable sessions.

**Milestone** — All three models can be downloaded, validated and loaded independently.

### Phase 4 — Protection engine

- [x] Adapt preprocessing, tiling, blending and SPSA-PGD processing.
- [x] Preserve upstream algorithm parameters and style/target mappings.
- [x] Replace Tauri events with progress and cancellation callbacks.
- [x] Remove automatic fallback noise.
- [x] Implement CPU, CoreML and optional CUDA execution providers.

**Milestone** — Each protection algorithm successfully processes images using its verified ONNX model.

### Phase 5 — Batch processing and automation

- [x] Implement directory traversal and recursive processing.
- [x] Reuse inference sessions across images.
- [x] Implement structured JSON results and batch summaries.
- [x] Handle partial failures, cancellation and output collisions.

**Milestone** — The CLI works reliably in unattended shell scripts and automated pipelines.

### Phase 6 — Distribution

- [x] Add cross-platform CI.
- [x] Package required ONNX Runtime libraries.
- [x] Produce release archives and checksums.
- [x] Document installation, model setup, usage examples and troubleshooting.
- [x] Keep model binaries separate from CLI release archives.

| Platform | Architecture | Acceleration |
|---|---|---|
| Linux | x86-64, ARM64 | CPU, optional CUDA on x86-64 |
| Windows | x86-64 | CPU, optional CUDA |
| macOS | ARM64 | CPU, CoreML |

Default builds must work without a dedicated GPU. In `auto` mode, prefer an available accelerator and fall back to CPU. If the user explicitly requests an unavailable provider, return a clear error.

**Milestone** — Each supported platform can run the packaged CLI outside the development environment.

## 5. Testing and acceptance criteria

### Automated tests

- Argument parsing, validation and default settings.
- Supported image formats and upstream resource limits.
- Seeded and unseeded watermark round trips, including Unicode.
- Incorrect watermark text, seed and capacity handling.
- Missing, corrupt, truncated and Git LFS placeholder models.
- Download integrity, interruption and recovery.
- Batch ordering, recursive paths, cancellation and overwrite protection.
- JSON output and exit-code consistency.

### Compatibility tests

The reference input in `tests/fixtures/gradient.png` is a synthetic 128 × 128 RGBA gradient generated by `tests/common/mod.rs`. The file `hope-re-2.6.3.png` was embedded by the upstream Rust watermark code using the text `希望 Chào` and seed 7. Tests require exact extraction and compare embedded RGB values with a tolerance of one level per channel.

The reference images `noise.png`, `glaze.png` and `nightshade.png` were rendered with the pinned upstream tiling, preprocessing and optimizer code on CPU. A standalone harness removed the desktop event dependency. Settings were intensity 30, one iteration, watercolor for Glaze and cat for Nightshade. Both test engines seed each tile with its one-based number. Tests require identical dimensions and alpha and a mean absolute RGB difference of at most 1 on a 0–255 scale. Normal CLI protection uses varying seeds.

The [real-model tests](README.md#development-and-releases) run separately from regular CI to avoid downloading approximately 1.05 GB on every test run.

### Definition of done

- [x] All three protection algorithms work with verified models.
- [x] Watermark operations are compatible with upstream images.
- [x] Single-file and batch workflows are fully scriptable.
- [x] Processing works offline after model installation.
- [x] The CLI has no Tauri, Node.js, Svelte or desktop application dependency.
- [x] Release archives pass installation and execution smoke tests on supported platforms.
- [x] `cargo fmt --check`, `cargo clippy` and `cargo test` pass.
- [x] Documentation explains model requirements, hardware support and the limitations of artwork protection and watermark verification.
