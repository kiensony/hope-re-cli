# Hope RE CLI parameter reference

This companion to [PLAN.md](PLAN.md) defines the implemented arguments, their mapping to [Hope RE v2.6.3](https://github.com/HopeArtOrg/hope-re/tree/v2.6.3) and the results scripts can expect.

## Command forms

```text
hope-re protect <INPUT> -o <OUTPUT> [OPTIONS]
hope-re watermark embed <INPUT> -o <OUTPUT> --text <TEXT> [OPTIONS]
hope-re watermark extract <INPUT> --length <BYTES> [OPTIONS]
hope-re watermark verify <INPUT> --expect <TEXT> [OPTIONS]
hope-re models status [OPTIONS]
hope-re models download <MODEL> [OPTIONS]
```

Angle brackets mark required values. Square brackets mark optional arguments. Each image command accepts one file or one directory. For a directory, the same settings apply to every image. Use lowercase names for algorithms, presets, styles, targets, models and devices. Supply numeric values as decimal integers.

### Shared options

| Parameter | Available on | Behavior when supplied |
|---|---|---|
| `-o, --output <PATH>` | `protect`, `watermark embed` | Required. Give a file path for one image or a destination directory for a batch. |
| `--recursive` | All image commands with directory input | Include subdirectories. By default, visit only the top level. |
| `--overwrite` | `protect`, `watermark embed` | Allow replacement of an existing output file. Input files remain protected. |
| `--models-dir <DIR>` | `protect`, `models status`, `models download` | Use this directory for model files. |
| `--json` | All six commands | Write one JSON result to stdout. A batch includes per-file results and summary counts. |
| `--quiet` | All six commands | Suppress progress and informational messages. Preserve results and errors. Can be combined with `--json`. |
| `-h, --help` | Root and every subcommand | Print help for the selected command and exit. |
| `-V, --version` | Root | Print the CLI version and exit. |

Reject unknown options, duplicate options and options outside their listed commands. Validate argument combinations before starting downloads or writing files.

## Protection

```bash
hope-re models download noise
hope-re protect artwork.png -o protected.jpg

hope-re models download glaze
hope-re protect artwork.png -o glazed.png --algorithm glaze --style watercolor --intensity 30

hope-re models download nightshade
hope-re protect ./artworks -o ./protected --algorithm nightshade --target cat \
  --render-quality 50 --output-quality 100 --recursive --json
```

| Parameter | Accepted values | Default | Effect |
|---|---|---|---|
| `--algorithm <NAME>` | `noise`, `glaze`, `nightshade` | `noise` | Select the protection method and its ONNX model. |
| `--preset <NAME>` | `preview`, `light`, `balanced`, `strong` | `balanced` | Set defaults for intensity and render quality together. |
| `--intensity <N>` | 1–50 | From preset (30 for `balanced`) | Set the strength of the pixel changes. Divide by 100 once before passing the value to the engine. |
| `--render-quality <N>` | 0, 25, 50, 75, 100 | From preset (75 for `balanced`) | Set the fraction of the algorithm's iteration budget used per tile. |
| `--output-quality <N>` | 1–100 | See encoding table | Set JPEG quality or select lossless PNG at 100. |
| `--style <NAME>` | `abstract`, `impressionist`, `cubist`, `sketch`, `watercolor` | `abstract` for Glaze | Valid only with `--algorithm glaze`. |
| `--target <NAME>` | `dog`, `cat`, `car`, `landscape`, `person`, `building`, `food`, `abstract` | `dog` for Nightshade | Valid only with `--algorithm nightshade`. |
| `--device <NAME>` | `auto`, `cpu`, `coreml`, `cuda` | `auto` | Select the inference provider. |

Resolve the algorithm before applying defaults for `--style` or `--target`. Noise takes neither. The style and target lists follow the models' zero-based index order. For example, `watercolor` maps to style 4 and `cat` maps to target 1.

### Protection presets

| `--preset` | `--intensity` | `--render-quality` |
|---|---:|---:|
| `preview` | 1 | 0 |
| `light` | 8 | 25 |
| `balanced` | 30 | 75 |
| `strong` | 50 | 100 |

Use at most one preset per `protect` command. Explicit `--intensity` and `--render-quality` values override their respective settings regardless of argument order.

```sh
# Keep light's render quality of 25 and raise intensity to 20.
hope-re protect artwork.png -o adjusted.png --preset light --intensity 20

# Keep strong's intensity of 50 and halve the iteration budget for the whole folder.
hope-re protect ./art -o ./protected --render-quality 50 --preset strong --recursive
```

Presets apply to every image in a batch. They leave `--algorithm`, `--style`, `--target`, `--device` and `--output-quality` unchanged. Even with `--preset strong`, the batch above writes JPEG at quality 92. Add `--output-quality 100` for [lossless PNG output](#output-encoding).

Use `preview` to check a downloaded model with minimal intensity. The single iteration can produce a different appearance from a longer render. Using `--render-quality 0` alone still runs one iteration at the default intensity of 30.

### Render quality and engine parameters

Use the [desktop defaults](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src/lib/stores/use-protection.svelte.ts), [algorithm settings](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/onnx_integration/protection/algorithms.rs) and [iteration calculation](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/onnx_integration/protection/mod.rs). For each tile, calculate `max(1, floor(max_iterations × render_quality / 100))`.

| Algorithm | 0 | 25 | 50 | 75 (default) | 100 |
|---|---:|---:|---:|---:|---:|
| Noise | 1 | 125 | 250 | 375 | 500 |
| Glaze | 1 | 150 | 300 | 450 | 600 |
| Nightshade | 1 | 187 | 375 | 562 | 750 |

Even at `--render-quality 0`, the selected model must be available. Keep tile size, overlap, optimizer settings and model indices internal to the engine.

### Output encoding

For a single image, the destination extension determines the format. For a batch, the quality determines the extension. Keep `--output-quality` unset until the destination is known so a `.png` path never inherits the JPEG default. Use the full 1–100 range supported by the [upstream encoder](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/onnx_integration/protection/encoding.rs).

| Destination | Quality omitted | Quality 1–99 | Quality 100 |
|---|---|---|---|
| Single `.jpg` or `.jpeg` | JPEG at 92 | JPEG at the requested quality | Reject |
| Single `.png` | Lossless PNG | Reject | Lossless PNG |
| Batch directory | `.jpg` at 92 | `.jpg` at the requested quality | Lossless `.png` |

Reject other output extensions for single images. For protection, choose PNG to retain transparency. JPEG discards the alpha channel. Watermark embedding has its own output rules.

### Device selection

- `auto` prefers CoreML on supported macOS builds or CUDA on CUDA-enabled Linux and Windows builds. If acceleration is unavailable, use CPU.
- `cpu` forces CPU inference. Explicit `coreml` or `cuda` requests fail if the provider is unavailable.
- Every device requires the verified model for the selected algorithm. Never substitute model-free noise.

## Watermarks

```bash
hope-re watermark embed artwork.png -o signed.png --text "Café" --seed 12345
hope-re watermark extract signed.png --length 5 --seed 12345
hope-re watermark verify signed.png --expect "Café" --seed 12345
```

| Parameter | Command | Requirement and meaning |
|---|---|---|
| `--text <TEXT>` | `embed` | Required. Embed 1–4,096 UTF-8 bytes and report the byte count. |
| `--length <BYTES>` | `extract` | Required. Read 1–4,096 bytes and return the decoded text. |
| `--expect <TEXT>` | `verify` | Required. Derive the length from 1–4,096 UTF-8 bytes and compare the extracted bytes exactly. |
| `--seed <N>` | All watermark commands | Optional. Accept 0–18,446,744,073,709,551,615. Omit for the default unseeded configuration. |

`Café` in the example uses five UTF-8 bytes. Preserve case, whitespace and Unicode representation. Use the same seed for all three operations, or omit it throughout. Supplying `0` selects seeded mode.

Follow the [upstream watermark format](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/blind_watermark/mod.rs). Embed the supplied bytes without a prefix and write RGB PNG. Require a `.png` destination for a single image. Check capacity for each image before embedding or reading. A 256 × 256 image can hold up to 128 bytes.

Embedding checks the final RGB pixels for exact recovery before writing. If the signature cannot be recovered, the command fails with code 1 and preserves existing outputs. Extraction returns decoded text. Verification checks the recovered bytes against the expected bytes. If the recovered bytes are invalid UTF-8, `extract` reports a decoding error and `verify` reports a mismatch. A match alone cannot establish authorship. Watermark commands require no ONNX models.

## Model management

```bash
hope-re models status --models-dir ./models --json
hope-re models download all --models-dir ./models
hope-re protect artwork.webp -o protected.png --models-dir ./models --device cpu
```

- `models status` takes no model argument. Inspect all three files locally and report each as ready, missing or invalid. A completed inventory succeeds even when files are missing.
- `models download <MODEL>` requires `noise`, `glaze`, `nightshade` or `all`. Skip verified files. Only this command may download models.
- Use `--models-dir` first, then the `HOPE_MODELS` environment variable, then `hope-re/models` inside the per-user cache. An override points directly to the directory containing the ONNX files.
- Load `<algorithm>_algorithm.onnx` only after checking its size and SHA-256 against the [pinned manifest](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/onnx_integration/model_downloader.rs). If a model is missing or invalid, show the matching download command and preserve any directory override.

## Files and batch processing

- Accept PNG, JPEG and WebP. During directory discovery, match `.png`, `.jpg`, `.jpeg` and `.webp` case-insensitively. Validate file contents before processing.
- Enforce the [input limits](https://github.com/HopeArtOrg/hope-re/blob/v2.6.3/src-tauri/src/image_input.rs) of 64 MiB and 16,384 pixels per axis. Allow up to 33,554,432 pixels for protection and 16,777,216 for watermark operations.
- Process files in stable relative-path order. Preserve subdirectories and replace the extension for each output. For example, `hope-re protect art -o out --recursive` maps `art/portraits/a.webp` to `out/portraits/a.jpg`.
- Reject a destination that is also an input or would receive two outputs, even with `--overwrite`. Check these conflicts before writing. When the output directory is inside the input directory, skip it during recursive discovery.
- Reject a destination containing `..` immediately after a directory that cannot be resolved. Creating the missing directory could change which file the path names.
- Create missing destination directories. Without `--overwrite`, report an existing output as a file error and leave it untouched.
- Continue past per-file failures, report each outcome and summarize the batch. Ctrl+C stops further work, removes incomplete outputs and keeps completed files.

## Results and exit codes

Send results to stdout and progress and diagnostics to stderr. Keep stdout free of progress text when `--json` is active. Errors should identify the affected option or path and explain how to correct it.

JSON results include `success` and `code`. Failures include `error`. Image results include `input` and the intended `output` when applicable. Single-file extraction without `--json` prints only the decoded text followed by a newline.

| Command | Additional JSON fields |
|---|---|
| `protect` | `algorithm` and the selected `device` |
| `watermark embed` | `length` in bytes |
| `watermark extract` | `text` |
| `watermark verify` | `verified` is true for a match and false for a mismatch |
| `models status`, `models download` | `all_ready` and a `models` array with `algorithm`, `path`, `status`, `expected_bytes`, `reason` and `downloaded` for each selected model |

A batch wraps the per-file objects in `results` and includes a `summary` with `total`, `succeeded` and `failed`. Counts cover attempted files. An invalid command or a conflict found before processing produces a single error object.

When a model operation fails partway through the selection, `models` retains completed records, `failed_model` names the model that stopped the command and `all_ready` is false.

| Code | Meaning |
|---|---|
| `0` | Successful command, including a completed model inventory |
| `1` | Processing, device, download or filesystem failure |
| `2` | Invalid arguments, incompatible options or conflicting output paths |
| `3` | Required model missing, invalid or unable to load |
| `4` | Watermark verification mismatch |
| `5` | Batch with both successes and failures |
| `130` | Interrupted by Ctrl+C |

If every batch item fails with the same code, return that code. If all fail with different codes, return `1`. Interruption takes precedence over the batch summary.

## Implementation checks

- [x] Define typed `clap` subcommands and shared options. Test help, required arguments, unknown values and invalid option combinations for every command.
- [x] Test all four presets with each algorithm and explicit overrides in either order.
- [x] Test numeric boundaries. Confirm intensity 30 reaches the engine as 0.30 and irrelevant algorithm defaults stay unset.
- [x] Exercise every encoding-table cell, including conflicting extensions, batch naming and overwrite protection.
- [x] Round-trip the UTF-8 example with and without a seed. Check wrong text, invalid lengths and image capacity.
- [x] Verify model directory precedence, offline operation, missing models and explicit device failures.
- [x] Check stdout, stderr and exit codes for quiet mode, JSON, partial batches and cancellation.
