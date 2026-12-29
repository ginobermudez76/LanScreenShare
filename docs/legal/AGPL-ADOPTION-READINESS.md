# Registro de cierre y activación formal de `AGPL-3.0-only`

Estado al 29 de diciembre de 2026: **COMPLETADO — `AGPL-3.0-only` adoptada formalmente en todo el repositorio**.

## 1. Requisitos técnicos y de terceros ya cerrados en `main`

1. **Exclusión verificada de Adobe DNG SDK y Google PIEX (`PR #60`)**:
   - `libSkiaSharp.dll` (`win-x64`) compilada limpiamente en CI (`skia-nodng-4.152.1-r1`) desde `mono/skia@723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e`, con archivo de *Corresponding Source* publicado (`skia-nodng-4.152.1-corresponding-source.tar.gz`) y compuerta *fail-closed* (`scripts/Verify-NoDngSkia.ps1`).
2. **Consolidación y entrega *fail-closed* de avisos de terceros (`THIRD-PARTY-NOTICES.md` + `licenses/`)**:
   - Verificadas las 6 variantes `.ttf` inmodificadas de `Inter` (`OFL-1.1` en `licenses/INTER-OFL-LICENSE.txt`).
   - Verificados `av_libglesv2.dll` (`AvaloniaUI/angle@cb8b4e1307a9d8f5ff56b8c5973bea4158ffead8`, `BSD-3-Clause` + `xxHash 0.8.2` `BSD-2-Clause` + cabeceras Khronos `MIT` en `licenses/ANGLE-THIRD-PARTY-NOTICES.txt`) y `libHarfBuzzSharp.dll` (`mono/SkiaSharp@2888c737ad016d584c74525e2d35db5097ea8576` sobre `harfbuzz@be97e9d678017d4ec66625fa2b17ef3485552cad`, `"Old MIT"` en `licenses/HARFBUZZSHARP-THIRD-PARTY-NOTICES.txt`).
   - Empaquetada la licencia `MIT` de `Virtual-Display-Driver 25.7.23` (`licenses/VIRTUAL-DISPLAY-DRIVER-LICENSE.txt` y `Drivers/VDD/LICENSE.txt`) y los avisos `LICENSE.TXT` + `THIRD-PARTY-NOTICES.TXT` del runtime `.NET 9.0` (`Microsoft.NETCore.App.Runtime.win-x64`) en compilaciones *self-contained*.
   - Verificada automáticamente la ausencia de `AvaloniaUI.DiagnosticsSupport.dll` y de directorios `runtimes/` ajenos a `win-x64` mediante `scripts/Verify-ThirdPartyNotices.ps1` tanto en CI como antes de Inno Setup.

## 2. Conformidad de contribuidores confirmada (29 de diciembre de 2026)

Confirmada la autorización de **Yandris Rivera Torres (`@yan2005dris-afk`)** para licenciar bajo **`AGPL-3.0-only`** sus aportaciones al workspace de 27 crates en Rust integradas en los commits `fad5b02` (PR #53) y `4786f96` (PR #52), registrada junto con el creador y mantenedor principal **Gino Maximiliano Bermúdez Santos (`@ginobermudez76`)** en [`CONTRIBUTORS.md`](../../CONTRIBUTORS.md).

## 3. Cambios de activación ejecutados

1. **Archivo `LICENSE` en la raíz (ejecutado)**: copiado el texto íntegro oficial desde [evidence/agpl-official.txt](evidence/agpl-official.txt) a [`LICENSE`](../../LICENSE) y verificado de forma *fail-closed* en `scripts/Stage-ThirdPartyNotices.ps1` y `scripts/Verify-ThirdPartyNotices.ps1`.
2. **Metadatos SPDX `AGPL-3.0-only` (ejecutado)**:
   - Añadido `<PackageLicenseExpression>AGPL-3.0-only</PackageLicenseExpression>` en [`Directory.Build.props`](../../Directory.Build.props) para los proyectos `.NET`.
   - Añadido `[workspace.package] license = "AGPL-3.0-only"` en [`Cargo.toml`](../../Cargo.toml) y `license.workspace = true` en los 27 manifiestos del workspace Rust.
3. **Instalador Inno Setup (ejecutado)**:
   - Configurado `LicenseFile=..\LICENSE` en [`installer/LanScreenShare.iss`](../../installer/LanScreenShare.iss).
4. **Gobernanza, oferta de fuente (`AGPL §§ 6 y 13`) y `ADR-006` (ejecutado)**:
   - Añadidos [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`CONTRIBUTORS.md`](../../CONTRIBUTORS.md), [`docs/adr/ADR-006-OPEN-SOURCE-LICENSING-AGPLV3.md`](../adr/ADR-006-OPEN-SOURCE-LICENSING-AGPLV3.md), sección `Licencia y Código Fuente Correspondiente` en [`README.md`](../../README.md) y oferta de fuente vinculada al commit exacto en `LanScreenShare.Core.Licensing.CorrespondingSourceOffer` + `LanScreenShare.Desktop.AboutLicenseWindow`.
