# Validación experimental aislada de `libSkiaSharp.dll` sin DNG (`win-x64`)

Ejecución del 28 de diciembre de 2026. Materializa la primera fase recomendada en [SKIA-WITHOUT-DNG-ASSESSMENT.md](SKIA-WITHOUT-DNG-ASSESSMENT.md) como prototipo aislado en `%LOCALAPPDATA%\Temp\skia-nodng`, **sin sustituir paquetes NuGet, archivos `.csproj`, scripts de publicación ni artefactos del repositorio**.

## Resultado ejecutivo

La compilación aislada de `mono/skia` en el commit auditado `723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e` con `skia_use_dng_sdk = false` y `skia_use_piex = false` produjo una biblioteca `libSkiaSharp.dll` (`win-x64`, Release) funcional y libre de Adobe DNG SDK y PIEX:

- **Ausencia verificada en 4 capas**: exclusión física en `DEPS` (directorios `dng_sdk` y `piex` inexistentes en disco durante toda la compilación), cierre transitivo GN de 86 targets con `0` referencias a `dng`/`piex` y grupo `//:raw` vacío, `0` entradas relacionadas entre los `3.019` insumos de Ninja (`ninja -t inputs SkiaSharp`), y `0` marcadores binarios/RTTI de DNG en la DLL resultante.
- **Paridad exacta de exportaciones e importaciones PE**: `990 / 990` símbolos C exportados idénticos a `SkiaSharp.NativeAssets.Win32 4.152.1` (`0` faltantes, `0` añadidos), mismas dependencias de sistema (`ole32.dll`, `FONTSUB.dll`, `USER32.dll`, `KERNEL32.dll` con CRT estático `/MT`) y mismas dependencias *delay-loaded* (`d3d12.dll`, `D3DCOMPILER_47.dll`).
- **Reducción de tamaño**: de `13.411.640` bytes a `10.158.080` bytes (`-3.253.560` bytes, `-24,26 %`).
- **Validación funcional y suite de pruebas**: superados los 7 ensayos en vivo sobre el grafo real `SkiaSharp 4.152.1` + `Avalonia 12.0.2` + `LanScreenShare.Media`/`Desktop` (verificando en `Process.Modules` el SHA-256 cargado en memoria) y los **261 / 261 tests** de `LanScreenShare.Tests` sobre una publicación `win-x64` aislada.

> **Estado tras integración en `main` (29 de diciembre de 2026):** la fase de integración descrita al final de este informe fue implementada y fusionada en `main` mediante el [PR #60](https://github.com/ginobermudez76/LanScreenShare/pull/60) (commit `16e79ee`). Todos los artefactos distribuidos `win-x64` (`desktop-app-release` en CI y `LanScreenShare-Setup.exe` generado con Inno Setup) sustituyen y verifican de forma *fail-closed* el binario oficial de NuGet por el artefacto compilado limpiamente en CI y publicado en el release inmutable [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1), eliminando Adobe DNG SDK y Google PIEX de las distribuciones binarias Windows x64.

---

## Entorno, commits y configuración reproducible

| Elemento | Valor registrado |
|---|---|
| Repositorio fuente | `https://github.com/mono/skia.git` |
| Commit `mono/skia` | `723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e` (correspondiente a `SkiaSharp` `4.152.1` / `47f1630989b6d4d5c347b01dcfc10f0fb49cce74`) |
| `SK_MILESTONE` / `SK_C_INCREMENT` | `152` / compatibles con `SkiaSharp 4.152.1` |
| Binario `gn.exe` | CIPD `git_revision:b2afae122eeb6ce09c52d63f67dc53fc517dbdc8` |
| `ninja.exe` | `1.12.1` (Visual Studio 2022 CMake/Ninja) |
| Compilador / Enlazador | MSVC `14.44.35207` (`Visual Studio 2022 Community v17.14.17`, `Hostx64/x64`) |
| Windows SDK | `10.0.22621.0` (`min_win_sdk_version` de `mono/skia` para `IDWriteFontSet4`) |
| Python para scripts GN | CPython `3.14.11` (`windows-x86_64`) |
| Tiempo de compilación en frío | `1.562,3 s` (`26,0 min`, `1.570` pasos Ninja) |

Se conservan como evidencia reproducible:
- Parche de sincronización sin DNG ni PIEX: [skia-nodng-deps.patch](evidence/skia-nodng-deps.patch)
- Argumentos exactos de GN (`args.gn`): [skia-nodng-args.gn](evidence/skia-nodng-args.gn)
- Cierre transitivo de targets GN (`86` targets): [skia-nodng-gn-deps.txt](evidence/skia-nodng-gn-deps.txt)

Los únicos cambios de configuración respecto a `native/windows/build.cake` (`47f1630989b6d4d5c347b01dcfc10f0fb49cce74`) fueron `skia_use_dng_sdk = false`, `skia_use_piex = false` y la selección del toolset MSVC `14.44.35207` local (omitiendo la ruta `/LIBPATH` de Spectre, dado que la receta original tampoco compila con `/Qspectre`).

---

## Comparación binaria, ABI y prueba de ausencia de DNG

Evidencia almacenada en [skia-nodng-abi-summary.txt](evidence/skia-nodng-abi-summary.txt), [skia-nodng-dependents.txt](evidence/skia-nodng-dependents.txt) y [skia-nodng-binary-markers.txt](evidence/skia-nodng-binary-markers.txt).

| Métrica | Oficial NuGet (`4.152.1`) | Compilación aislada sin DNG |
|---|---|---|
| Tamaño `libSkiaSharp.dll` | `13.411.640` bytes | `10.158.080` bytes (`-24,26 %`) |
| SHA-256 | `3DEEAA66897FB0C4EBDA7D85044702B05B7FBFB380DF9BA86DACB82DF2171D3D` | `21E9A76127B72D288D2C061FC0C775DD93CB54BA1C07D323325D28BEF73E041A` |
| Símbolos C exportados (`dumpbin /exports`) | `990` | `990` (`0` faltantes, `0` añadidos) |
| Importaciones directas (`dumpbin /dependents`) | `ole32.dll`, `USER32.dll`, `FONTSUB.dll`, `KERNEL32.dll` | `ole32.dll`, `FONTSUB.dll`, `USER32.dll`, `KERNEL32.dll` |
| Importaciones *delay-loaded* | `d3d12.dll`, `D3DCOMPILER_47.dll` | `d3d12.dll`, `D3DCOMPILER_47.dll` |
| Insumos `dng`/`piex`/`SkRaw` en Ninja | Activos en receta oficial | `0` de `3.019` insumos |
| Marcadores `dng_negative::DefloatStage2`, `.?AVdng_host@@`, `.?AVdng_negative@@`, `dng_host`, `dng_info` | `True` (presentes) | `False` (`0` coincidencias) |

---

## Validación funcional con `LanScreenShare` y Avalonia 12.0.2

El registro íntegro de ejecución se conserva en [skia-nodng-functional-validation.txt](evidence/skia-nodng-functional-validation.txt).

1. **Verificación de módulo cargado en memoria (`Process.Modules`)**: el arnés `SkiaNoDngValidator` comprobó en tiempo de ejecución que la única instancia de `libSkiaSharp.dll` cargada en el proceso coincidía exactamente con el SHA-256 `21E9A76127B72D288D2C061FC0C775DD93CB54BA1C07D323325D28BEF73E041A`, descartando cualquier carga accidental desde la caché NuGet.
2. **Captura y escalado BGRA (`LanScreenShare.Media.ScreenCaptureServiceBase.PrepareResizedBitmap`)**: escalado lineal de un frame `1920x1080` (`Bgra8888`, `Premul`) con degradado multicolor a `1280x720` sin artefactos ni errores.
3. **Composición de cursor (`LanScreenShare.Media.CursorSpriteRenderer.DrawCursor`)**: trazado vectorial con `SKPathBuilder`, relleno/borde antialiased y composición sobre el frame redimensionado.
4. **Codificación/decodificación JPEG (`ScreenCaptureServiceBase.EncodeJpeg` + `SKBitmap.Decode`)**: ida y vuelta satisfactoria (`15.217` bytes JPEG → `1280x720`), confirmando que `libjpeg-turbo` permanece plenamente operativo tras desactivar `raw`/`dng_sdk`/`piex`.
5. **Codecs PNG y WebP (`libpng` / `libwebp`)**: ida y vuelta satisfactoria (`78.694` bytes PNG y `8.266` bytes WebP).
6. **Renderizado UI Avalonia `12.0.2` + tipografía `Inter` + `WriteableBitmap`**: inicialización real con `UsePlatformDetect().WithInterFont()`, renderizado *offscreen* en `RenderTargetBitmap` combinando `TextBlock` con fuente `Inter`, `Image` desde stream JPEG y `WriteableBitmap` `Bgra8888` bloqueado/copiado por puntero, exportando un PNG válido de `33.843` bytes.
7. **Gestor de fuentes DirectWrite y `pathops` (`SKFontManager.Default` + `SKPath.Op`)**: resolución de `Segoe UI` en Windows, extracción de contornos de glifos y operación booleana `SKPathOp.Intersect` satisfactoria.
8. **Rechazo controlado de entrada DNG/TIFF-RAW**: ante una cabecera TIFF little-endian con etiqueta `DNGVersion` (`0xC612`), `SKCodec.Create` devolvió `null` limpiamente y `Avalonia.Media.Imaging.Bitmap` lanzó excepción gestionada controlada sin violación de acceso ni bloqueo nativo.
9. **Suite completa `LanScreenShare.Tests` sobre `dotnet publish -r win-x64` aislado**: sustituyendo `libSkiaSharp.dll` en la carpeta publicada aislada, pasaron **261 / 261 tests (`0` errores)**. También se verificó en una publicación aislada de `LanScreenShare.Desktop` (`-c Release -r win-x64`) que existe una única ubicación `libSkiaSharp.dll` en la raíz publicada para el reemplazo post-publish.

---

## Requisitos para la fase de integración y estado final en `main` (29 de diciembre de 2026)

Los tres requisitos de integración identificados tras el prototipo aislado fueron implementados, verificados y fusionados en `main` mediante el [PR #60](https://github.com/ginobermudez76/LanScreenShare/pull/60) (commit `16e79ee`):

1. **Automatización reproducible en CI (cumplido)**: `.github/workflows/build-skia-nodng.yml` y `native/skia-nodng/Build-SkiaNoDng.ps1` compilaron en `main` desde `mono/skia@723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e` con `native/skia-nodng/DEPS.nodng` y `native/skia-nodng/win-x64.args.gn` (`run 52540121000`), publicando el release inmutable [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1):
   - `libSkiaSharp.dll`: `10.277.376` bytes, `SHA-256: D6E6ED8138A45373CAD86979C4FBF719C219029A219DA962AA871B6601BF5807`, `990 / 990` exportaciones C, `76` targets GN, `3.020` insumos Ninja y `0` entradas/marcadores de `dng_sdk`, `piex` o `SkRawCodec`.
   - `skia-nodng-win-x64.zip`: `4.918.864` bytes, `SHA-256: 25A3EE20302C7A26B2E1AAE9906D8EB73400B2823BD7656A5CB8B4885A1EBEF7`.
2. **Sustitución y verificación *fail-closed* post-publish (cumplido)**: `native/skia-nodng/manifest.json`, `scripts/Install-NoDngSkia.ps1` y `scripts/Verify-NoDngSkia.ps1` reemplazan `libSkiaSharp.dll` tanto en `installer/Build-Installer.ps1` (después de las tres publicaciones `Desktop`, `DisplayWatchdog`, `SecureHost` y antes de Inno Setup) como en `.github/workflows/ci.yml` (`desktop-app-release` con `--runtime win-x64 --no-self-contained`), rechazando el SHA-256 oficial con DNG (`3DEEAA66...`), cualquier binario de otro RID y cualquier marcador `dng_negative`/`dng_host`/`dng_info`/`DefloatStage2`/`SkRawCodec`/`piex::`.
3. **Fuente correspondiente y avisos bajo AGPL-3.0-only (cumplido)**: el release [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1) distribuye `skia-nodng-4.152.1-corresponding-source.tar.gz` (`169.869.297` bytes, `SHA-256: 2BD386B5DD5E2D6FD044A0478CDFF6DC8C56A21802C2D47A77CCBF37789BACC9`) con el árbol exacto de `mono/skia`, los 11 componentes efectivos de `DEPS.nodng` y los scripts/argumentos de construcción, mientras que cada paquete distribuido incorpora `licenses/THIRD-PARTY-NOTICES-SKIA-NODNG.txt` (incluyendo la atribución obligatoria al *Independent JPEG Group*) y `licenses/skia-nodng-provenance.json`.
