# Third-Party Software Notices and Information

**LanScreenShare** incorporates or aggregates third-party open-source software libraries, native binaries, fonts, and optional drivers listed in this document. Each third-party component retains its own original copyright and license terms; nothing in this notice relicenses third-party components or font software.

In distributed Windows (`win-x64`) builds and installer packages (`LanScreenShare-Setup.exe`), verbatim standalone notice files are also delivered inside the `licenses/` directory alongside the application executables:

- `licenses/THIRD-PARTY-NOTICES-SKIA-NODNG.txt` — Full license texts for DNG-free native `libSkiaSharp.dll` (`win-x64`, `skia-nodng-4.152.1-r1`) and its 11 active native dependencies (excluding Adobe DNG SDK and Google PIEX).
- `licenses/skia-nodng-provenance.json` — Build provenance, commit hashes, SHA-256 digests, and Corresponding Source reference for `libSkiaSharp.dll`.
- `licenses/ANGLE-THIRD-PARTY-NOTICES.txt` — Full license texts for `av_libglesv2.dll` (`Avalonia.Angle.Windows.Natives 2.1.25547.20250602`: ANGLE `BSD-3-Clause`, `xxHash 0.8.2` `BSD-2-Clause`, and Khronos `MIT` headers).
- `licenses/HARFBUZZSHARP-THIRD-PARTY-NOTICES.txt` — Full license texts for `HarfBuzzSharp 8.3.1.3` (`MIT`) and native `libHarfBuzzSharp.dll` (HarfBuzz `"Old MIT"`).
- `licenses/INTER-OFL-LICENSE.txt` — Full `SIL Open Font License 1.1` text and SHA-256 inventory of the 6 unmodified `Inter` font files embedded in `Avalonia.Fonts.Inter.dll`.
- `licenses/VIRTUAL-DISPLAY-DRIVER-LICENSE.txt` (and `Drivers/VDD/LICENSE.txt` when bundled) — Full `MIT` license for `Virtual-Display-Driver 25.7.23`.
- `licenses/DOTNET-RUNTIME-LICENSE.txt` and `licenses/DOTNET-RUNTIME-THIRD-PARTY-NOTICES.txt` — Included in self-contained builds (`LanScreenShare-Setup.exe`) that redistribute the `.NET 9.0` (`win-x64`) runtime.

> **Required Independent JPEG Group Attribution (`libjpeg-turbo` in `libSkiaSharp.dll`):**  
> *This software is based in part on the work of the Independent JPEG Group.*

---

## 1. Managed .NET Dependencies Distributed in Release (`win-x64`)

All managed NuGet dependencies distributed in Release builds of `LanScreenShare.Desktop`, `LanScreenShare.DisplayWatchdog`, and `LanScreenShare.SecureHost` are licensed under the **MIT License** (see verbatim MIT text in Section 6 below).

> **Note on Development / Test-Only Dependencies:**  
> `AvaloniaUI.DiagnosticsSupport 2.2.1` is restricted to `#if DEBUG` development builds (`PrivateAssets="All"`, `IncludeAssets="None"` in Release) and is verified absent from all Release publications and installers. Unit test dependencies (`MSTest 3.6.4`, `Microsoft.NET.Test.Sdk 17.12.0`, `Microsoft.Testing.Platform 1.4.3`, `Newtonsoft.Json 13.0.1`, `System.Reflection.Metadata 1.6.0`) belong solely to `LanScreenShare.Tests` and are not distributed.

| Package | Version | License | Copyright Notice | Upstream |
| :--- | :--- | :--- | :--- | :--- |
| `Avalonia`, `Avalonia.Desktop`, `Avalonia.Fonts.Inter` (wrapper), `Avalonia.FreeDesktop`, `Avalonia.FreeDesktop.AtSpi`, `Avalonia.HarfBuzz`, `Avalonia.Native`, `Avalonia.Remote.Protocol`, `Avalonia.Skia`, `Avalonia.Themes.Fluent`, `Avalonia.Win32`, `Avalonia.X11` | `12.0.2` | `MIT` | Copyright 2013-2026 © The AvaloniaUI Project | https://github.com/AvaloniaUI/Avalonia |
| `MicroCom.Runtime` | `0.11.4` | `MIT` | Copyright 2021 © Nikita Tsukanov | https://github.com/kekekeks/MicroCom |
| `Tmds.DBus.Protocol` | `0.92.0` | `MIT` | Copyright (c) Tom Deseyn | https://github.com/tmds/Tmds.DBus |
| `SkiaSharp` (managed wrapper) | `4.152.1` | `MIT` | Copyright (c) 2015-2016 Xamarin, Inc.; Copyright (c) 2017-2026 Microsoft Corporation | https://github.com/mono/SkiaSharp |
| `HarfBuzzSharp` (managed wrapper) | `8.3.1.3` | `MIT` | Copyright (c) 2015-2016 Xamarin, Inc.; Copyright (c) 2017-2024 Microsoft Corporation | https://github.com/mono/SkiaSharp |
| `NAudio.Core`, `NAudio.Wasapi` | `3.3.0` | `MIT` | Copyright © Mark Heath 2026 | https://github.com/naudio/NAudio |
| `Vortice.DirectX`, `Vortice.DXGI`, `Vortice.Direct3D11`, `Vortice.MediaFoundation` | `3.8.3` | `MIT` | Copyright (c) Amer Koleci and Contributors | https://github.com/amerkoleci/Vortice.Windows |
| `Vortice.Mathematics` | `2.1.0` | `MIT` | Copyright (c) Amer Koleci and Contributors | https://github.com/amerkoleci/Vortice.Mathematics |
| `SharpGen.Runtime`, `SharpGen.Runtime.COM` | `2.4.2-beta` | `MIT` | Copyright (c) 2010-2017 Alexandre Mutel, 2017-2023 Jeremy Koritzinsky, 2023-2024 Amer Koleci | https://github.com/SharpGenTools/SharpGenTools |
| `Microsoft.IO.RecyclableMemoryStream` | `3.0.1` | `MIT` | © Microsoft Corporation. All rights reserved. | https://github.com/microsoft/Microsoft.IO.RecyclableMemoryStream |
| `Microsoft.Extensions.DependencyInjection.Abstractions`, `Microsoft.Extensions.Logging.Abstractions`, `System.IO.Pipelines` | `8.0.0` | `MIT` | © Microsoft Corporation. All rights reserved. | https://github.com/dotnet/runtime |
| `System.Numerics.Tensors` (`9.0.0`), `System.Text.Json` (`9.0.1`), `System.Security.Cryptography.ProtectedData` (`10.0.14`) | `9.0.0`–`10.0.14` | `MIT` | © Microsoft Corporation. All rights reserved. | https://github.com/dotnet/runtime |

---

## 2. Native Windows (`win-x64`) Libraries

### 2.1 DNG-Free Native `libSkiaSharp.dll` (`skia-nodng-4.152.1-r1`)

Distributed `win-x64` packages replace the official NuGet `libSkiaSharp.dll` with a clean-room Windows x64 build compiled from `mono/skia` at commit `723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e` with `skia_use_dng_sdk = false` and `skia_use_piex = false` (**excluding** Adobe DNG SDK and Google PIEX):

- **Binary Release**: https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1
- **`libSkiaSharp.dll` (`win-x64`) SHA-256**: `D6E6ED8138A45373CAD86979C4FBF719C219029A219DA962AA871B6601BF5807`
- **Corresponding Source Archive**: `skia-nodng-4.152.1-corresponding-source.tar.gz` (`SHA-256: 2BD386B5DD5E2D6FD044A0478CDFF6DC8C56A21802C2D47A77CCBF37789BACC9`), published at https://github.com/ginobermudez76/LanScreenShare/releases/download/skia-nodng-4.152.1-r1/skia-nodng-4.152.1-corresponding-source.tar.gz alongside build scripts in `native/skia-nodng/`.
- **Active Native Subcomponents & Licenses** (full texts in `licenses/THIRD-PARTY-NOTICES-SKIA-NODNG.txt` and `native/skia-nodng/THIRD-PARTY-NOTICES-SKIA-NODNG.txt`):
  - **Skia** (`723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e`) — `BSD-3-Clause` (Copyright (c) 2011 Google Inc.)
  - **brotli** (`6d03dfbedda1615c4cba1211f8d81735575209c8`) — `MIT` (Copyright 2009, 2010, 2013-2016 by the Brotli Authors)
  - **D3D12MemoryAllocator** (`169895d529dfce00390a20e69c2f516066fe7a3b`) — `MIT` (Copyright (c) 2019-2022 Advanced Micro Devices, Inc.)
  - **libexpat** (`624da0f593bb8d7e146b9f42b06d8e6c80d032a3`) — `MIT` (Copyright (c) 1998-2000 Thai Open Source Software Center Ltd and Clark Cooper; Copyright (c) 2001-2022 Expat maintainers)
  - **libjpeg-turbo** (`ccfbe1c82a3b6dbe8647ceb36a3f9ee711fba3cf`) — `BSD-3-Clause`, `IJG` (Independent JPEG Group), and `Zlib`
  - **libpng** (`ed217e3e601d8e462f7fd1e04bed43ac42212429`) — `Libpng` (PNG Reference Library License v2)
  - **libwebp** (`845d5476a866141ba35ac133f856fa62f0b7445f`) — `BSD-3-Clause` (Copyright (c) 2010, Google Inc.)
  - **SPIRV-Cross** (`b8fcf307f1f347089e3c46eb4451d27f32ebc8d3`) — `Apache-2.0` (Copyright 2015-2021 Arm Limited)
  - **Vulkan-Headers** (`2a6265eb70ab79cd3be68aff773ff7ffed1eb2b4`) — `Apache-2.0 OR MIT` (Copyright 2015-2024 The Khronos Group Inc.)
  - **VulkanMemoryAllocator** (`a6bfc237255a6bac1513f7c1ebde6d8aed6b5191`) — `MIT` (Copyright (c) 2017-2024 Advanced Micro Devices, Inc.)
  - **Wuffs** (`e3f919ccfe3ef542cfc983a82146070258fb57f8`) — Selected under `Apache-2.0` (Copyright 2017 The Wuffs Authors)
  - **zlib** (`646b7f569718921d7d4b5b8e22572ff6c76f2596`) — `Zlib` (Copyright (C) 1995-2024 Jean-loup Gailly and Mark Adler)

### 2.2 Native `av_libglesv2.dll` (`Avalonia.Angle.Windows.Natives 2.1.25547.20250602`)

Compiled from `AvaloniaUI/angle` (`cb8b4e1307a9d8f5ff56b8c5973bea4158ffead8`) with Direct3D backend only (`angle_enable_vulkan=false`, `angle_enable_gl=false`, `angle_enable_null=false`):

- **The ANGLE Project** — `BSD-3-Clause` (Copyright 2018 The ANGLE Project Authors; Portions Copyright 2013-2025 The AvaloniaUI Project).
- **xxHash 0.8.2** (`0f2dd4a1cb103e3fc8c55c855b821eb24c6d82c3`) — `BSD-2-Clause` (Copyright (c) 2012-2014, Yann Collet).
- **Khronos EGL / OpenGL ES Headers** — `MIT` (Copyright (c) 2007-2018 The Khronos Group Inc.).
- Full verbatim texts: `licenses/ANGLE-THIRD-PARTY-NOTICES.txt`.

### 2.3 Native `libHarfBuzzSharp.dll` (`HarfBuzzSharp.NativeAssets.Win32 8.3.1.3`)

Compiled from `mono/SkiaSharp` (`2888c737ad016d584c74525e2d35db5097ea8576`, `libHarfBuzzSharp.vcxproj`) over `harfbuzz/harfbuzz` (`be97e9d678017d4ec66625fa2b17ef3485552cad`):

- **HarfBuzz Text Shaping Engine** — HarfBuzz `"Old MIT"` License (Copyright © 1998-2019 Google, Inc., Facebook, Inc., Mozilla Foundation, Codethink Limited, Nokia Corporation, Keith Stribley, Martin Hosken and SIL International, Chris Wilson, Behdad Esfahbod, David Turner, Red Hat, Inc., and Werner Lemberg).
- **HarfBuzzSharp C Shim** — `MIT` (Copyright (c) 2015-2016 Xamarin, Inc.; Copyright (c) 2017-2024 Microsoft Corporation).
- Full verbatim texts: `licenses/HARFBUZZSHARP-THIRD-PARTY-NOTICES.txt`.

---

## 3. Font Software (`Inter` v3.19 — SIL Open Font License 1.1)

`Avalonia.Fonts.Inter 12.0.2` embeds six unmodified TrueType font files (`Inter-Thin.ttf`, `Inter-Light.ttf`, `Inter-Regular.ttf`, `Inter-Medium.ttf`, `Inter-SemiBold.ttf`, `Inter-Bold.ttf`).

- **Copyright**: Copyright (c) 2016-2020 The Inter Project Authors (`"Inter"` is a trademark of Rasmus Andersson, https://github.com/rsms/inter).
- **License**: `SIL Open Font License, Version 1.1` (`OFL-1.1`). The font software remains licensed solely under `OFL-1.1`; full verbatim license text and per-file SHA-256 hashes are provided in `licenses/INTER-OFL-LICENSE.txt`.

---

## 4. Bundled Optional Driver & Self-Contained .NET Runtime

### 4.1 Virtual Display Driver (`25.7.23`)

When `LanScreenShare-Setup.exe` is built without `-SkipVddDownload`, it bundles `VirtualDisplayDriver-x86.Driver.Only.zip` (`SHA-256: E24210692B442B39AF763536330CE78B423F19342B7A7792C26DE3944E418B3A`) under `Drivers\VDD\`:

- **Copyright**: Copyright (c) 2024 Virtual Display (https://github.com/VirtualDrivers/Virtual-Display-Driver/tree/25.7.23).
- **License**: `MIT` (full text in `licenses/VIRTUAL-DISPLAY-DRIVER-LICENSE.txt` and `Drivers/VDD/LICENSE.txt`).

### 4.2 .NET 9.0 Runtime (`Microsoft.NETCore.App.Runtime.win-x64`)

Self-contained Windows installer builds include the Microsoft `.NET 9.0` runtime (`MIT` License, Copyright (c) .NET Foundation and Contributors) along with its third-party runtime notices in:

- `licenses/DOTNET-RUNTIME-LICENSE.txt`
- `licenses/DOTNET-RUNTIME-THIRD-PARTY-NOTICES.txt`

---

## 5. In-Repository Rust Migration Workspace (`Cargo.lock`, Not Distributed in .NET Installer)

The repository also contains an in-progress 27-crate Rust workspace (`Cargo.toml` / `Cargo.lock`) that is **not** compiled into or distributed with the `.NET` Windows application or `LanScreenShare-Setup.exe`. Per the verified inventory in `docs/legal/evidence/rust-inventory.csv` (`cargo metadata --locked`), its 96 external `crates.io` dependencies use permissive licenses:

- Dual/multi-licensed crates where **`MIT`** is selected (`MIT OR Apache-2.0`, `Apache-2.0 OR MIT`, `Apache-2.0 OR ISC OR MIT`, `Unlicense OR MIT`, `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`), plus `MIT` + `Unicode-3.0` for Unicode data tables (`unicode-ident`).
- Single-licensed crates under **`MIT`**, **`ISC`** (`untrusted`, `webpki-roots`), **`BSD-3-Clause`** (`subtle`), **`Apache-2.0`**, and **`Apache-2.0 AND ISC`** (`ring 0.17.14`, including BoringSSL/OpenSSL-derived C and assembly cryptography notices).
- The macOS app bundles the notices of its linked crates and of the Rust standard library in `LanScreenShare.app/Contents/Resources/Legal` (generated by `packaging/macos/package-macos.sh`). Dedicated binary notices will be generated the same way for any other Rust binary distribution.

---

## 6. Standard MIT License Text

```text
MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
