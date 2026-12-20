# Third-Party Notices

PulseUART is licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)** — see [LICENSE](LICENSE).

This project bundles or statically links open-source components governed by their respective licenses. All of the licenses below are compatible with distribution as part of a GPL-3.0 program.

## Direct & Notable Dependencies (`rust-ui/Cargo.lock`)

| Crate | Version | License (SPDX) | Repository |
| --- | --- | --- | --- |
| `gpui-kit` | `1.0.0` | `Apache-2.0` | https://github.com/longbridge/gpui-kit |
| `gpui-component` | `1.0.0` | `Apache-2.0` | https://github.com/longbridge/gpui-kit |
| `gpui-kit-assets` | `1.0.0` | `Apache-2.0` | https://github.com/longbridge/gpui-kit |
| `gpui-fast` | `0.1.23` | `Apache-2.0` | https://github.com/longbridge/gpui-fast |
| `serialport` | `4.10.1` | `MPL-2.0` | https://github.com/serialport/serialport-rs |
| `option-ext` | `0.2.0` | `MPL-2.0` | https://github.com/soc/option-ext |
| `chrono` | `0.4.46` | `MIT OR Apache-2.0` | https://github.com/chronotope/chrono |
| `regex` | `1.13.2` | `MIT OR Apache-2.0` | https://github.com/rust-lang/regex |
| `encoding_rs` | `0.8.44` | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | https://github.com/hsivonen/encoding_rs |
| `smol` | `2.0.2` | `Apache-2.0 OR MIT` | https://github.com/smol-rs/smol |
| `rfd` | `0.15.4` | `MIT` | https://github.com/PolyMeilex/rfd |
| `serde` | `1.0.230` | `MIT OR Apache-2.0` | https://github.com/serde-rs/serde |
| `serde_json` | `1.0.157` | `MIT OR Apache-2.0` | https://github.com/serde-rs/json |
| `embed-resource` (build) | `3.0.12` | `MIT` | https://github.com/nabijaczleweli/rust-embed-resource |
| `ryu` | `1.0.23` | `Apache-2.0 OR BSL-1.0` | https://github.com/dtolnay/ryu |
| `xxhash-rust` | `0.8.21` | `BSL-1.0` | https://github.com/DoumanAsh/xxhash-rust |

Additional transitive crates in `rust-ui/Cargo.lock` are licensed under permissive SPDX identifiers including `MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `Unicode-3.0`, `Zlib`, `BSL-1.0`, `0BSD`, `CC0-1.0`, and `Unlicense`.

### Notice Obligations

- **Apache-2.0** (`gpui-kit`, `gpui-component`, `gpui-kit-assets`, `gpui-fast`, etc.): Copyright belongs to their respective authors and Longbridge contributors. Licensed under the Apache License, Version 2.0 (<https://www.apache.org/licenses/LICENSE-2.0>). Any `NOTICE` files included in upstream crates remain applicable to those components.
- **MPL-2.0** (`serialport`, `option-ext`): Licensed under the Mozilla Public License, Version 2.0 (<https://www.mozilla.org/en-US/MPL/2.0/>). Unmodified upstream crate source code is publicly available from their repositories above.
- **MIT / BSD / Zlib / BSL-1.0 / Unicode-3.0**: Copyright belongs to the respective crate authors.

## Design Reference & Assets

- **Visual Inspiration**: The desktop UI layout takes visual/aesthetic inspiration only from [Argus](https://github.com/Ray-lea/Argus). No source code, SVG markup, or image assets from Argus are included in this project.
- **Author Card SVGs**: `rust-ui/assets/liuliu-qaq-{light,dark}.svg` and `rust-ui/assets/noxiouskoala1-{light,dark}.svg` are original clean-room assets created for PulseUART with freshly generated procedural noise textures and SMIL animations.
- **Author Avatar Images**: `rust-ui/assets/avatar-liuliu.jpg` and `rust-ui/assets/avatar-koala.jpg` are the respective authors' profile avatars and remain outside the GPL-3.0 code license; all rights remain with their original creators.

## Trademarks & Independence

`STM32` is a trademark of STMicroelectronics. `FlyMcu` and `WHEELTEC` belong to their respective owners. PulseUART is an independent open-source interoperability tool and is not affiliated with, endorsed by, or sponsored by any of those entities.
