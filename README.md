# img2lv

Convert common static images (PNG, JPEG, WebP, BMP, etc.) to and from LVGL v9 image data.

The [Rust library](https://github.com/laride/img2lv/blob/main/crates/img2lv/README.md), [CLI](https://github.com/laride/img2lv/blob/main/crates/img2lv/README.md#command-line) and npm bindings for Node.js and browsers (WebAssembly) share the same conversion code.

```sh
cargo add img2lv --no-default-features
cargo install img2lv
img2lv encode assets/ -o generated/ --cf RGB565
```

## JavaScript

Compatibility with other JS runtimes such as Deno and Bun has not been tested.

You can try out the features of this repository online at https://laride.github.io/img2lv/.

## Installation

```bash
npm install img2lv
# or
yarn add img2lv
# or
pnpm add img2lv
```

The package ships prebuilt native binaries for major platforms. In environments where a native binary is unavailable, it automatically falls back to a WASI-based WebAssembly build.

## Usage

### Node.js

```js
import { readFileSync, writeFileSync } from 'node:fs'
import { imageToBin, imageToC, lvglToPng } from 'img2lv'

const png = readFileSync('icon.png')

// Convert to LVGL binary format — only `cf` is required, everything else is optional
const bin = imageToBin(png, { cf: 'ARGB8888' })
writeFileSync('icon.bin', bin)

// Convert to LVGL C source file with LZ4 compression
const cSource = imageToC(png, 'icon.png', null, { cf: 'RGB565', compress: 'LZ4' })
writeFileSync('icon.c', cSource)

// Convert LVGL binary back to PNG
const pngOut = lvglToPng(bin)
writeFileSync('icon_out.png', pngOut)
```

### Browser

The browser entry point loads the WASM build automatically:

```js
import { imageToBin } from 'img2lv'

const file = await fetch('/icon.png').then((r) => r.arrayBuffer())
const bin = imageToBin(Buffer.from(file), { cf: 'ARGB8888' })
```

The browser WASM build uses shared `WebAssembly.Memory`, which requires `SharedArrayBuffer`. Modern browsers only expose `SharedArrayBuffer` in a [cross-origin isolated](https://developer.mozilla.org/en-US/docs/Web/API/SharedArrayBuffer#security_requirements) context. Your page must be served with these response headers:

```
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Embedder-Policy: require-corp
```

If you control the server or dev server, configure the headers there. For example, with Vite:

```js
// vite.config.js
export default {
  server: {
    headers: {
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
    },
  },
  preview: {
    headers: {
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
    },
  },
}
```

On static hosts that do not let you set custom headers (e.g. GitHub Pages), use a client-side workaround such as [`coi-serviceworker`](https://github.com/gzuidhof/coi-serviceworker). Place `coi-serviceworker.min.js` next to your `index.html` and load it before your app:

```html
<script src="coi-serviceworker.min.js"></script>
```

The script registers a service worker that injects the required COOP/COEP headers. The page reloads once on first visit; after that, `crossOriginIsolated` should be `true`.

You will also need a `Buffer` polyfill in the browser (e.g. the [`buffer`](https://www.npmjs.com/package/buffer) package) and assign it to `globalThis.Buffer` before calling the library.

C array parsing (`isCArray = true`) is not available in the browser build.

## API

API documentation generated from doc comments is available at https://laride.github.io/img2lv/doc/.

### `imageToBin(input, options)`

Convert an encoded image to LVGL binary format.

| Parameter              | Type      | Description                                                                        |
| ---------------------- | --------- | ---------------------------------------------------------------------------------- |
| `input`                | `Buffer`  | Encoded image bytes (PNG, JPEG, WebP, BMP, etc.)                                   |
| `options.cf`           | `string`  | **Required.** Color format (see table below), or `'AUTO'` / `'OPTIMIZED'`          |
| `options.background`   | `number`  | Background color as 24-bit RGB (e.g. `0xFF0000`). Default: `0`                     |
| `options.align`        | `number`  | Stride alignment in bytes (any positive integer). Default: `1`                     |
| `options.premultiply`  | `boolean` | Pre-multiply RGB channels with alpha. Default: `false`                             |
| `options.compress`     | `string`  | `'NONE'`, `'RLE'`, or `'LZ4'`. Default: `'NONE'`                                   |
| `options.rgb565Dither` | `boolean` | Enable ordered dithering for RGB565 variants. Default: `false`                     |
| `options.nemaGfx`      | `boolean` | Byte-swap palette indices for NEMA GFX accelerator compatibility. Default: `false` |

**Returns:** `Buffer` — LVGL binary data (12-byte header + pixel data)

Input constraints:

- Image width and height must both be at least `1`.
- LVGL stores `w`, `h`, and `stride` in 16-bit header fields. In practice this means width, height, and the final aligned stride must all fit within `65535`.
- Very wide images may still be rejected even when `width <= 65535`, because higher-bpp formats and large `align` values can push the computed stride past the LVGL header limit.

### `imageToC(input, inputName, outputName, options)`

Convert an encoded image to a LVGL C source file.

| Parameter    | Type             | Description                                               |
| ------------ | ---------------- | --------------------------------------------------------- |
| `input`      | `Buffer`         | Encoded image bytes                                       |
| `inputName`  | `string`         | Original filename (used for variable naming)              |
| `outputName` | `string \| null` | Override variable name, or `null` to derive from filename |
| `options`    | `ConvertOptions` | Same options as `imageToBin`                              |

**Returns:** `string` — C source code containing the `lv_image_dsc_t` descriptor

The same dimension and stride limits from `imageToBin()` apply here. An explicit `outputName` must be an ASCII C identifier and cannot be a C keyword. Pass `null` to derive a valid symbol automatically.

### `generateCSymbol(inputName)`

Preview the symbol used by `imageToC` when `outputName` is null. The helper removes the directory and extension, replaces punctuation and spaces with underscores, and prefixes digit-leading names and C keywords with `img_`. Non-Latin stems without ASCII letters or digits get a stable hash suffix. Automatic naming is silent. Different filenames can produce the same symbol, so check for duplicates when combining resources.

```typescript
generateCSymbol('my-icon.png') // my_icon
generateCSymbol('123.png') // img_123
generateCSymbol('int.png') // img_int
generateCSymbol('图标.png') // img_ followed by eight hex digits
```

### `lvglToPng(input, options?)`

Convert LVGL image data back to PNG.

| Parameter          | Type      | Description                                                    |
| ------------------ | --------- | -------------------------------------------------------------- |
| `input`            | `Buffer`  | LVGL binary data, or UTF-8 encoded C source                    |
| `options.isCArray` | `boolean` | `true` if input is a C array from `imageToC`. Default: `false` |

**Returns:** `Buffer` — PNG file bytes

> C array parsing is intended for testing and debugging only and should not be relied on in production.

### `lvglToRgba(input, options?)`

Decode LVGL image data to raw RGBA pixels.

| Parameter          | Type      | Description                                                    |
| ------------------ | --------- | -------------------------------------------------------------- |
| `input`            | `Buffer`  | LVGL binary data, or UTF-8 encoded C source                    |
| `options.isCArray` | `boolean` | `true` if input is a C array from `imageToC`. Default: `false` |

**Returns:** `Buffer` — Raw RGBA pixel data (4 bytes per pixel, row-major)

### `lvglWidth(input, options?)` / `lvglHeight(input, options?)`

Get image dimensions from LVGL data. Accept the same `options` as `lvglToPng`.

**Returns:** `number`

## Supported Color Formats

| Format                    | Description                                                                            |
| ------------------------- | -------------------------------------------------------------------------------------- |
| `I1` / `I2` / `I4` / `I8` | Indexed with 2 / 4 / 16 / 256 color palette                                            |
| `A1` / `A2` / `A4` / `A8` | Alpha-only                                                                             |
| `AL88`                    | 8-bit luminance + 8-bit alpha                                                          |
| `L8`                      | 8-bit grayscale                                                                        |
| `RGB565`                  | 16-bit RGB (little-endian)                                                             |
| `RGB565_SWAPPED`          | 16-bit RGB (big-endian)                                                                |
| `RGB565A8`                | 16-bit RGB + separate alpha plane                                                      |
| `ARGB8565`                | 16-bit RGB + inline alpha byte                                                         |
| `RGB888`                  | 24-bit RGB                                                                             |
| `ARGB8888`                | 32-bit RGBA                                                                            |
| `XRGB8888`                | 32-bit RGB (alpha forced to 0xFF)                                                      |
| `ARGB8888_PREMULTIPLIED`  | 32-bit premultiplied RGBA                                                              |
| `AUTO`                    | Match the Python reference behavior for automatic indexed selection                    |
| `OPTIMIZED`               | Automatically compress indexed palettes when that produces a smaller LVGL indexed tier |

### AUTO vs OPTIMIZED

- `AUTO` is intended to stay compatible with the Python reference converter. In particular, for source indexed PNG files it preserves the original palette/index stream and selects the LVGL indexed tier from the source palette size.
- `OPTIMIZED` is specific to this Rust/JS project and does not exist in the Python reference converter.
- `OPTIMIZED` may rewrite indexed palettes when that can reduce the LVGL output size. If the resulting indexed tier is not smaller than the original one, the original palette is kept.

## Supported Platforms

Prebuilt native binaries are provided for:

- **Windows** — x64, ARM64
- **macOS** — x64, ARM64 (Apple Silicon)
- **Linux** — x64 (glibc / musl), ARM64 (glibc / musl)
- **FreeBSD** — x64

A **WebAssembly** (WASI) fallback is included for all other environments, including browsers.

## Building from Source

### Prerequisites

- [Rust](https://rustup.rs/) (stable toolchain)
- [Node.js](https://nodejs.org/) >= 18
- [Yarn](https://yarnpkg.com/) 4.x

### Development

```bash
# Install dependencies
yarn install

# Build native addon (debug)
yarn build:debug

# Build native addon (release)
yarn build

# Run tests
yarn test

# Format code
yarn format

# Lint
yarn lint # JS
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p img2lv -- --help
```

> **Tip:** Before submitting a PR, make sure to run at least one build, format the code, and run both the JS and Rust lint checks.

### Web demo and API documentation

The private Astro workspace uses the local WASM build, the root README and `index.d.ts`. After `yarn install`, run:

```sh
rustup target add wasm32-wasip1-threads
yarn build:wasm
yarn demo:dev
```

Open `http://localhost:4321/img2lv/`. Rebuild WASM after editing Rust. Run `yarn demo:check` and `yarn demo:build` to verify the site. GitHub Actions builds the demo on pull requests and deploys `demo/dist` from `main` to GitHub Pages.

### Cross-compilation

To build for a specific target:

```bash
yarn build --target aarch64-apple-darwin
yarn build --target x86_64-unknown-linux-musl -x
yarn build --target wasm32-wasip1-threads
```

For musl targets, [Zig](https://ziglang.org/) and `cargo-zigbuild` are required.

## Reference Compatibility

This project's conversion logic is based on the official LVGL Python conversion script, which can be found in the `reference/` directory.
Most behaviors are intentionally kept compatible with that version, but there are also a few implementation differences in this project:

- `AUTO` for non-indexed inputs follows the Rust implementation's own palette analysis path instead of the Python script's `pngquant`-based conversion flow.
- `OPTIMIZED` is specific to this project and does not exist in the Python reference converter. It may rewrite indexed palettes when a smaller LVGL indexed tier can be used without changing the visible result.
- Fully transparent RGB variants may be normalized or merged during indexed conversion so visually identical transparent pixels do not consume multiple palette entries.
- `ARGB8888_PREMULTIPLIED` is decoded back to straight-alpha RGBA/PNG by un-premultiplying the stored RGB channels, instead of reproducing the Python script's decode behavior byte-for-byte.
- Premultiplication math is not identical in every format. In particular, some Rust paths use `/ 255` where the Python script uses `>> 8`, so `premultiply=true` output is not guaranteed to be byte-identical to the reference implementation.

## Releases

Keep the workspace version, exact core dependency and npm version in sync. Regenerate Cargo.lock and the JS bindings, run the tests, and tag the tested main commit with `vX.Y.Z`. CI validates the versions and ancestry before publishing img2lv to npm and crates.io. The N-API crate stays private.

Rust releases use crates.io Trusted Publishing via GitHub Actions OIDC. Before tagging the first automated release, register this repository and workflow `CI.yml` as a trusted publisher on `img2lv`. Use a fresh version for the release. Rerun failed jobs to resume a partially completed release.

## License

MIT
