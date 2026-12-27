# Hope RE CLI

`hope-re` protects artwork and embeds or verifies invisible text watermarks. It runs locally on individual images or directories. Watermarks work immediately. Protection requires one explicit download per algorithm.

This standalone Rust port adapts the [Hope RE v2.6.3 backend](https://github.com/HopeArtOrg/hope-re/tree/bbf569c8f58870da69fff5ba8c5bae7e53de6177/src-tauri/src) under the [MIT license](LICENSE). It has no GUI, Tauri or Node.js dependency.

## Install

1. Open [GitHub Releases](https://github.com/kiensony/hope-re-cli/releases) and download the archive for your platform and its matching `.sha256` file. Windows uses `.zip`. Linux and macOS use `.tar.gz`. Choose the `-cuda` variant for NVIDIA acceleration.
2. Check the archive against its checksum before extracting it. Each release also includes `SHA256SUMS` for all six archives.
3. Add the extracted directory to `PATH`. Keep any provider libraries next to the executable. Run `hope-re --version` and `hope-re --help` to check the installation.

For builds before the first release or between releases, open [Actions → Build](https://github.com/kiensony/hope-re-cli/actions/workflows/build.yml), choose a successful run and download the **Artifact** for your platform. Unzip the artifact to get the archive and its checksum.

To build from the repository, use Rust 1.95 or newer and the platform's C/C++ build tools. The first build fetches Rust dependencies and the ONNX Runtime distribution pinned by [`ort`](https://ort.pyke.io/). No models are bundled.

```sh
cargo build --release --locked
./target/release/hope-re --help
```

On Windows the executable is `target\release\hope-re.exe`. The examples below assume the binary directory is on `PATH`.

| Platform | Standard build | Optional build |
|---|---|---|
| Linux x86-64 | CPU | CUDA |
| Linux ARM64 | CPU | |
| Windows x86-64 | CPU | CUDA |
| macOS ARM64 | CoreML and CPU | |

Build CUDA separately with `cargo build --release --locked --features cuda --target-dir target/cuda`. The pinned CUDA provider targets CUDA 13. Install a compatible NVIDIA driver and the [ONNX Runtime CUDA dependencies](https://onnxruntime.ai/docs/execution-providers/CUDA-ExecutionProvider.html). GPU drivers and NVIDIA libraries are provided by the host.

## Protect an image

```sh
hope-re models download noise
hope-re models status
hope-re protect artwork.png -o preview.png --preset preview
hope-re protect artwork.png -o protected.png
```

### Protection presets

Use [`--preset`](PARAMETERS.md#protection-presets) with Noise, Glaze or Nightshade to set both the intensity of pixel changes and the number of iterations per tile. Omitting it keeps the original `balanced` settings. Run `hope-re protect --help` to see the choices offline.

| Preset | `--intensity` | `--render-quality` | When to use it |
|---|---:|---:|---|
| `preview` | 1 | 0 | Check setup with one iteration per tile. |
| `light` | 8 | 25 | Limit pixel changes and spend less time rendering. |
| `balanced` | 30 | 75 | Use the default settings, including 375 iterations per Noise tile. |
| `strong` | 50 | 100 | Use the maximum intensity and iteration budget. Changes may be more visible. |

Large images can take a long time on CPU. Use `preview` to check your setup, then try your intended preset on one image before processing a folder. The final render can look different from the preview.

You can override `--intensity` or `--render-quality` before or after `--preset`. The Nightshade example below keeps the full iteration budget of `strong` and lowers intensity to 40.

```sh
hope-re models download glaze
hope-re protect artwork.png -o glazed.png --algorithm glaze --style watercolor --preset light

hope-re models download nightshade
hope-re protect artwork.webp -o shaded.jpg --algorithm nightshade --target cat --preset strong --intensity 40
```

- A preset applies to every image in a folder. It leaves the algorithm, device and file format unchanged. For lossless PNG batches, add `--output-quality 100`.
- `--device auto` tries the accelerator in the build and uses CPU if initialization fails. Specify `--device cpu` to force CPU. Explicit `cuda` or `coreml` requests fail if unavailable.
- Choose PNG for lossless output with transparency. JPEG drops alpha and defaults to quality 92.
- Keep your originals. The algorithms change pixels and can create visible artifacts. Their effectiveness depends on downstream processing and training methods. They cannot guarantee that artwork will be excluded from training or imitation.

### Model storage

Only `models download` fetches models. Each model from the [pinned v2.6.3 release](https://github.com/HopeArtOrg/hope-re/releases/tag/v2.6.3) is about 351 MB. `hope-re models download all` uses about 1.05 GB. Already verified files are skipped. Downloads are checked for size and SHA-256 before installation. Protection checks the exact bytes used for inference and stops if the selected model cannot be used.

Use `--models-dir DIR` on model commands and `protect`, or set `HOPE_MODELS` to the directory containing the `.onnx` files. The flag takes precedence. The default is `hope-re/models` under the per-user cache directory. To work offline, download once on a connected machine and copy the three `*_algorithm.onnx` files or just the ones you need.

```sh
hope-re models download noise --models-dir ./models
hope-re models status --models-dir ./models --json
hope-re protect artwork.png -o result.jpg --models-dir ./models --device cpu
```

## Watermark an image

```sh
hope-re watermark embed artwork.png -o signed.png --text "Café" --seed 12345
hope-re watermark extract signed.png --length 5 --seed 12345
hope-re watermark verify signed.png --expect "Café" --seed 12345
```

Embedding writes **RGB PNG**, discards alpha and reports the UTF-8 byte length. Save this length and the optional seed. `Café` occupies five bytes. Use the same seed to read the watermark, or omit it throughout. A seed of zero selects seeded mode.

The CLI checks that it can recover the exact text from the final RGB pixels before saving. Very bright or uniform areas can erase watermark bits even when the image has enough capacity. If this check fails, the CLI leaves any earlier output untouched.

Verification derives the read length from the expected text and compares the raw bytes exactly. Case, spaces and Unicode representation matter. This format stores no length or authentication tag. A match alone cannot prove authorship. Recompression, cropping or other edits can prevent recovery. Verify the final file before sharing it.

## Process folders and automate

```sh
hope-re protect ./art -o ./protected --preset balanced --recursive --output-quality 100 --json
hope-re watermark embed ./art -o ./signed --text "Artist Name" --recursive
hope-re watermark verify ./signed --expect "Artist Name" --recursive --json --quiet
```

Directory inputs include top-level PNG, JPEG and WebP files. `--recursive` mirrors subfolders, skips symlinks found during discovery and excludes an existing destination subtree. Each batch uses stable path order and one inference session. Batch protection produces `.jpg` unless quality 100 selects `.png`. Watermark embedding always produces `.png`.

Two inputs with the same destination, such as `sky.jpg` and `sky.webp`, stop the batch before writing. Existing files are preserved unless you specify `--overwrite`. Inputs are protected even with that flag. A failed image leaves other results intact. Ctrl+C keeps completed files and discards in-progress temporary files.

Use `--json` for one result on stdout. Progress and diagnostics go to stderr. `--quiet` suppresses progress. A successful single-image verification looks like this.

```json
{"code":0,"input":"signed.png","success":true,"verified":true}
```

Batch JSON contains `results` and a `summary` with `total`, `succeeded` and `failed` counts for attempted files. For model inventories check `all_ready` or the relevant entry in `models`. A completed inventory returns zero even when files are missing.

| Exit | Meaning |
|---|---|
| 0 | Success |
| 1 | Processing, device, download or filesystem failure, or mixed errors when every file fails |
| 2 | Invalid arguments or conflicting destinations |
| 3 | Missing, invalid or unloadable model |
| 4 | Watermark mismatch |
| 5 | Some batch items succeeded and others failed |
| 130 | Interrupted |

If every file fails with the same code, the batch returns that code. See [PARAMETERS.md](PARAMETERS.md) for the full flag reference, limits and encoding rules.

## Troubleshooting

- **Missing model, unexpected size, hash mismatch or Git LFS pointer** — Run `hope-re models download <algorithm>` with the same model directory as `protect`. Use `models status --json` to check resolved paths.
- **Provider initialization failed** — Check that the archive matches your platform, its adjacent libraries are present, and the required drivers are installed. Try `--device cpu`.
- **Watermark capacity or decoding error** — Use a larger image or shorter text. Check the original byte length, seed and lossless signed image. A 256 × 256 image holds at most 128 bytes.
- **Output already exists** — Choose a new path or specify `--overwrite` to replace an earlier result.

## Development and releases

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -m unittest discover -s scripts
```

Regular tests use small local fixtures and require no models. To run the separate CPU integration tests on a POSIX shell, set an absolute model path.

```sh
export HOPE_MODELS="$PWD/target/test-models"
cargo run --release --locked -- models download all
cargo test --release --locked -- --ignored --nocapture
```

The manual [Model tests workflow](.github/workflows/model-tests.yml) runs the entire suite with all three models on Linux using the minimum supported Rust version. See the [compatibility tests](PLAN.md#compatibility-tests) for fixture provenance and numerical tolerances.

The [Build workflow](.github/workflows/build.yml) runs on branch pushes, pull requests, `v*` tags and manual runs. Each of the six jobs checks formatting, runs Clippy and the regular tests, packages the CLI, and smoke-tests the extracted binary before uploading its archive and checksum. Linux and Windows x86-64 each have a separate CUDA job. The macOS ARM64 job includes CoreML.

Ordinary builds use local fixtures. Version tags and manual runs with `test_model` enabled also download Noise and render an image with `--preset preview` from each extracted archive. [Manual runs](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow) become available once the workflow is on the default branch.

For a local build use Python 3.11+ and `python3 scripts/package.py` or `python3 scripts/package.py --cuda`. With a configured cross-compiler and Rust target, pass `--target aarch64-unknown-linux-gnu` for Linux ARM64. On the target platform, run `python3 scripts/smoke.py <archive>` on the resulting file in `dist/`. Add `--models-dir DIR` to exercise a local Noise model.

[ONNX Runtime license and notices](licenses/) accompany the archives. The [implementation plan](PLAN.md) tracks platform verification.

### Publish a GitHub release

Set the CLI version in `Cargo.toml`, run `cargo check` to refresh `Cargo.lock`, and commit any changes. Tag the tested commit with `v` followed by that exact version. For version `0.1.0`, these commands trigger a **public release**.

```sh
git tag -a v0.1.0 -m "Hope RE v0.1.0"
git push origin refs/tags/v0.1.0
```

Only a newly pushed version tag starts publication. Branch pushes, pull requests and manual builds stay read-only. Versions such as `0.2.0-rc.1` produce a prerelease.

After all six builds and model smoke tests pass, the release job checks the filenames, SHA-256 hashes and tag commit. It uses the built-in `GITHUB_TOKEN` to publish the tested archives, their six checksums and `SHA256SUMS` with generated release notes. Only this job gets permission to write repository contents.

To check a release locally without publishing, put the six archives and their matching checksum files together in a clean directory. Run `python3 scripts/release.py v0.1.0 --assets DIR` with the matching version to verify the files and write `DIR/SHA256SUMS`.
