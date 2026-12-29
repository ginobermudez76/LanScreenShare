# ADR-006: Adopción de Licencia Open Source `AGPL-3.0-only` y Cumplimiento *Fail-Closed* de Terceros

* **Estado:** Aceptado
* **Fecha:** 2026-12-29
* **Módulos afectados:** Todo el repositorio (`.NET` y workspace `Rust`), `LanScreenShare.Core`, `LanScreenShare.Desktop`, `native/skia-nodng`, `scripts/`, `installer/`, `.github/workflows/`
* **Decisores:** Gino Maximiliano Bermúdez Santos (Mantenedor Principal), con conformidad expresa de Yandris Rivera Torres para las aportaciones del workspace Rust
* **Relacionado:** Auditoría legal en `docs/legal/` (`LICENSE-AUDIT.md`, `SKIA-WITHOUT-DNG-VALIDATION.md`, `RUST-MIGRATION-LICENSE-AUDIT.md`)

---

## 1. Contexto

**LanScreenShare** nació sin un archivo `LICENSE` explícito en la raíz del repositorio, mientras evolucionaba hacia una plataforma completa de streaming de pantalla en red, control remoto, transferencia de archivos, monitor virtual inalámbrico y una migración multiplataforma en curso hacia Rust + Flutter.

Antes de formalizar la licencia del proyecto se ejecutó una auditoría técnica y documental exhaustiva (`docs/legal/`) sobre:
1. Los 7 proyectos `.NET 9.0` / `Avalonia 12.0.2`, dependencias transitivas NuGet, fuentes tipográficas (`Inter`), controlador opcional (`Virtual-Display-Driver 25.7.23`) y runtime `.NET` *self-contained*.
2. Las bibliotecas nativas distribuidas en Windows (`libSkiaSharp.dll`, `av_libglesv2.dll`, `libHarfBuzzSharp.dll`), donde se detectó que el binario oficial `SkiaSharp.NativeAssets.Win32 4.152.1` incorporaba **Adobe DNG SDK** (`dng_sdk`), cuya sección 5 exige indemnización comercial más amplia que la permitida por `AGPL-3.0-only` §7(f).
3. El workspace de 27 crates en Rust (`123` paquetes en `Cargo.lock`) aportado en los PRs #53 y #52.

## 2. Decisión

1. **Adoptar exclusivamente GNU Affero General Public License v3.0 (`AGPL-3.0-only`) para todo el código propio del repositorio:**
   - Garantiza las cuatro libertades del software libre (uso, estudio, modificación y redistribución, incluso comercial) asegurando mediante copyleft fuerte y la **sección 13** que las versiones modificadas utilizadas para ofrecer servicios o interacción remota en red pongan su *Corresponding Source* a disposición de los usuarios conectados.
   - Se fija explícitamente el identificador SPDX `AGPL-3.0-only` en `LICENSE`, `Directory.Build.props` (`.NET`) y `[workspace.package]` de `Cargo.toml` (`Rust`), tras contar con la conformidad expresa de todos los autores del código del repositorio (`CONTRIBUTORS.md`).

2. **Eliminar de raíz Adobe DNG SDK y Google PIEX mediante compilación limpia y compuertas *fail-closed*:**
   - En lugar de depender de interpretaciones inciertas sobre la sublicencia de DNG §1/§5, el proyecto compila `libSkiaSharp.dll` (`win-x64`) en CI (`.github/workflows/build-skia-nodng.yml`) desde `mono/skia@723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e` con `skia_use_dng_sdk = false` y `skia_use_piex = false`, publicando tanto el binario como su archivo íntegro de *Corresponding Source* (`skia-nodng-4.152.1-corresponding-source.tar.gz`) en el release inmutable `skia-nodng-4.152.1-r1`.
   - `scripts/Install-NoDngSkia.ps1` y `scripts/Verify-NoDngSkia.ps1` sustituyen y verifican por SHA-256 y ausencia de marcadores binarios cada publicación en CI y antes de Inno Setup.

3. **Preservar licencias individuales de terceros y ofrecer fuente correspondiente vinculada al binario exacto:**
   - Los componentes permisivos (`MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `Apache-2.0`, `IJG`, `Zlib`, `Libpng`, `ISC`, `Unicode-3.0`) y las fuentes `Inter` (`SIL Open Font License 1.1`) mantienen sus licencias originales documentadas en `THIRD-PARTY-NOTICES.md` y `licenses/*`, verificadas de forma *fail-closed* por `scripts/Verify-ThirdPartyNotices.ps1` (que también bloquea ensamblados exclusivos de `Debug` como `AvaloniaUI.DiagnosticsSupport`).
   - `CorrespondingSourceOffer` (`LanScreenShare.Core.Licensing`) extrae el hash exacto del commit Git incrustado en `AssemblyInformationalVersionAttribute` y expone en la interfaz gráfica (`AboutLicenseWindow`) los enlaces exactos al código fuente correspondiente de la aplicación y de `libSkiaSharp` sin DNG, cumpliendo `AGPL-3.0-only` §§ 6 y 13.

## 3. Consecuencias

* **Positivas:**
  - Cumplimiento verificable y automatizado en CI e instalador (`LanScreenShare-Setup.exe` presenta `LICENSE` mediante `LicenseFile` e instala `LICENSE`, `THIRD-PARTY-NOTICES.md` y `licenses/*`).
  - Cero dependencia de código sujeto a indemnización de Adobe DNG SDK y reducción de ~24 % en el tamaño de `libSkiaSharp.dll` manteniendo paridad exacta de ABI (`990/990` símbolos C).
* **Compromisos de mantenimiento:**
  - Al actualizar `SkiaSharp` o añadir futuros targets nativos (Linux/macOS/Android o binarios Rust/Flutter), deberá generarse su correspondiente artefacto libre de DNG y actualizar `native/skia-nodng/manifest.json` y `THIRD-PARTY-NOTICES.md`.
  - La cobertura de patentes de códecs como H.264/AVC mediante APIs del sistema operativo (Media Foundation / hardware) continúa siendo independiente de la licencia de copyright del código fuente y debe evaluarse según jurisdicción y modelo de distribución comercial.
