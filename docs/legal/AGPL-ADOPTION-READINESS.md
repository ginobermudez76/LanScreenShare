# Protocolo de activación final de `AGPL-3.0-only`

Estado al 29 de diciembre de 2026: **Listo para activación inmediata una vez recibida la confirmación escrita del contribuidor de Rust**.

## 1. Requisitos técnicos y de terceros ya cerrados en `main`

1. **Exclusión verificada de Adobe DNG SDK y Google PIEX (`PR #60`)**:
   - `libSkiaSharp.dll` (`win-x64`) compilada limpiamente en CI (`skia-nodng-4.152.1-r1`) desde `mono/skia@723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e`, con archivo de *Corresponding Source* publicado (`skia-nodng-4.152.1-corresponding-source.tar.gz`) y compuerta *fail-closed* (`scripts/Verify-NoDngSkia.ps1`).
2. **Consolidación y entrega *fail-closed* de avisos de terceros (`THIRD-PARTY-NOTICES.md` + `licenses/`)**:
   - Verificadas las 6 variantes `.ttf` inmodificadas de `Inter` (`OFL-1.1` en `licenses/INTER-OFL-LICENSE.txt`).
   - Verificados `av_libglesv2.dll` (`AvaloniaUI/angle@cb8b4e1307a9d8f5ff56b8c5973bea4158ffead8`, `BSD-3-Clause` + `xxHash 0.8.2` `BSD-2-Clause` + cabeceras Khronos `MIT` en `licenses/ANGLE-THIRD-PARTY-NOTICES.txt`) y `libHarfBuzzSharp.dll` (`mono/SkiaSharp@2888c737ad016d584c74525e2d35db5097ea8576` sobre `harfbuzz@be97e9d678017d4ec66625fa2b17ef3485552cad`, `"Old MIT"` en `licenses/HARFBUZZSHARP-THIRD-PARTY-NOTICES.txt`).
   - Empaquetada la licencia `MIT` de `Virtual-Display-Driver 25.7.23` (`licenses/VIRTUAL-DISPLAY-DRIVER-LICENSE.txt` y `Drivers/VDD/LICENSE.txt`) y los avisos `LICENSE.TXT` + `THIRD-PARTY-NOTICES.TXT` del runtime `.NET 9.0` (`Microsoft.NETCore.App.Runtime.win-x64`) en compilaciones *self-contained*.
   - Verificada automáticamente la ausencia de `AvaloniaUI.DiagnosticsSupport.dll` y de directorios `runtimes/` ajenos a `win-x64` mediante `scripts/Verify-ThirdPartyNotices.ps1` tanto en CI como antes de Inno Setup.

## 2. Único requisito previo pendiente

Recibir y archivar la confirmación escrita expresa de **Yandris Rivera Torres (`@yan2005dris-afk`)** autorizando licenciar bajo **`AGPL-3.0-only`** sus aportaciones al workspace de 27 crates en Rust integradas en los commits `fad5b02` (PR #53) y `4786f96` (PR #52), utilizando el texto preparado en [RUST-MIGRATION-LICENSE-AUDIT.md](RUST-MIGRATION-LICENSE-AUDIT.md).

## 3. Lista de cambios de un solo paso tras recibir la confirmación

Una vez recibida dicha confirmación, ejecutar en un único PR:

1. **Archivo `LICENSE` en la raíz**: copiar el texto íntegro oficial ya preservado en [evidence/agpl-official.txt](evidence/agpl-official.txt) a `LICENSE` en la raíz del repositorio (y copiar `LICENSE` junto a `THIRD-PARTY-NOTICES.md` en `scripts/Stage-ThirdPartyNotices.ps1` y `scripts/Verify-ThirdPartyNotices.ps1`).
2. **Metadatos SPDX (`AGPL-3.0-only`)**:
   - Añadir `<PackageLicenseExpression>AGPL-3.0-only</PackageLicenseExpression>` en `Directory.Build.props` para los proyectos `.NET`.
   - Añadir `[workspace.package] license = "AGPL-3.0-only"` en `Cargo.toml` y `license.workspace = true` en los 27 manifiestos del workspace Rust.
3. **Instalador Inno Setup (`installer/LanScreenShare.iss`)**:
   - Añadir `LicenseFile=..\LICENSE` en la sección `[Setup]` para presentar `AGPL-3.0-only` durante el asistente de instalación.
4. **Gobernanza, oferta de fuente (AGPL §6 / §13) y ADR-006**:
   - Añadir `CONTRIBUTING.md`, `CONTRIBUTORS.md` (reconociendo a Gino Maximiliano Bermúdez Santos y a Yandris Rivera Torres), `docs/adr/ADR-006-OPEN-SOURCE-LICENSING-AGPLV3.md`, sección `Licencia` en `README.md` y enlace visible en la UI/Acerca de hacia el código fuente correspondiente de la versión exacta ejecutada y al release `skia-nodng-4.152.1-r1`.
