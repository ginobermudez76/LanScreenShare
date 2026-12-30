# Auditoría A del licenciamiento actual

Revisión del 20 de diciembre de 2026. Evaluación técnica documental, sin certificación jurídica.

## Conclusión

**REQUIRES_LEGAL_REVIEW** tras la investigación complementaria. DiagnosticsSupport no aporta código al Release win-x64 publicado y System.Reflection.Metadata tiene licencia MIT comprobada. Se confirmó DNG en la DLL y se acotó la cuestión a su indemnización comercial y permiso de sublicencia frente a AGPL §7. Los componentes revisados con licencias permisivas tienen obligaciones atendibles. El GIF histórico y libmicrohttpd no constituyen bloqueos acreditados del target actual. Véanse [la ampliación inicial](LICENSE-FOLLOWUP.md) y [el análisis detallado de DNG y Skia](SKIA-NATIVE-COMPATIBILITY.md), que actualiza las clasificaciones preliminares de este informe. No se ha demostrado una incompatibilidad definitiva con AGPL-3.0-only. La [revisión del antecedente Debian](DNG-DEBIAN-REVIEW.md) corrige su atribución como posición institucional. La [investigación jurídica de sublicencia](DNG-SUBLICENSE-REVIEW.md) localiza doctrina general favorable, pero ninguna aclaración Adobe aplicable que libere de indemnización a los destinatarios sucesivos. El punto sigue pendiente.

## Alcance y evidencia

Rama main, commit `45e9b66a81c936976bf25d2fcb848580d1bec74e`, árbol inicialmente limpio. Se revisaron los siete proyectos .NET, historial de autores, archivos de instalador y metadatos NuGet locales. SDK instalado 9.0.306. La enumeración válida fue `dotnet list LanScreenShare.sln package --include-transitive --format json`. El intento con `--no-restore` fue rechazado por esta versión del SDK.

El [inventario por proyecto](evidence/nuget-inventory.csv) contiene versiones resueltas, dependencias directas y transitivas, licencia declarada, clasificación y enlace al paquete. La [salida del SDK](evidence/dotnet-packages.json) conserva la evidencia original. Representa los assets disponibles, sin certificar que coincidan con cada RID y configuración de publicación. No existe un inventario verificado de los archivos de cada instalador publicado.

## Licenciamiento y titularidad

No se encontró LICENSE ni historial de archivos de licencia mediante `git log --all -- '*LICENSE*'`. La disponibilidad pública no equivale a un permiso de reutilización. El historial de HEAD contiene 224 commits atribuidos a Gino Maximiliano Bermúdez Santos bajo dos correos. Esto acredita atribución Git, sin demostrar titularidad jurídica ni procedencia de cada fragmento.

`gh release list` y `git tag` no devolvieron entradas. No se verificaron distribuciones fuera de GitHub. No corresponde cambiar retroactivamente sus condiciones. Los PR abiertos son #48 del mantenedor y #51 de Yandris Rivera Torres, presentado el 18 de diciembre de 2026. La auditoría B documenta el segundo. No se obtuvo conformidad expresa del contribuidor.

## Matriz y obligaciones

| Grupo | Estado | Obligaciones y pendientes |
|---|---|---|
| Paquetes con expresión MIT, Apache-2.0 o BSD en el inventario | COMPATIBLE_WITH_OBLIGATIONS | Conservar copyright, texto y avisos. Apache exige atender NOTICE cuando exista y avisar modificaciones. La clasificación se refiere a la licencia declarada del paquete |
| AvaloniaUI.DiagnosticsSupport 2.2.1 | CONDITIONAL | FAQ oficial permite referencia pública y compilación. No se distribuye su DLL en el Release comprobado. Redistribución Debug pendiente |
| Avalonia.Angle.Windows.Natives 2.1.25547.20250602 | CONDITIONAL | El nuspec remite a LICENSE. Se leyó el encabezado BSD de ANGLE, falta revisar todos sus componentes y avisos |
| System.Reflection.Metadata 1.6.0 | COMPATIBLE_WITH_OBLIGATIONS | MIT comprobada en LICENSE.TXT del paquete y commit oficial. Conservar licencia y avisos |
| Inter, Skia, HarfBuzz y bibliotecas nativas | CONDITIONAL | La licencia del wrapper no sustituye los permisos de fuentes, componentes incorporados y binarios por plataforma |
| .NET incluido en publicaciones self-contained | CONDITIONAL | Incluir licencias y avisos del runtime realmente redistribuido |
| Windows, DirectX, DXGI, WASAPI y Media Foundation | CONDITIONAL | Diferenciar llamadas a APIs del sistema de redistribución de sus DLL. Evaluar la excepción de bibliotecas del sistema según el artefacto efectivo |
| Virtual Display Driver 25.7.23 | COMPATIBLE_WITH_OBLIGATIONS | LICENSE MIT de la etiqueta verificada. ZIP coincide con SHA-256 fijado y carece del texto de licencia, que debe acompañar la distribución |

Los permisos MIT/BSD permiten actividad comercial preservando sus condiciones. Apache-2.0 incorpora condiciones y concesiones de patentes que deben conservarse. Ninguno de estos datos demuestra una licencia global de patentes para el producto.

Las dependencias de pruebas y compilación están identificadas por proyecto. Que una herramienta participe en el build no implica que todo su código se distribuya. DiagnosticsSupport tiene IncludeAssets=None y PrivateAssets=All fuera de Debug, por lo que debe comprobarse la exclusión efectiva antes de resolver su impacto sobre las distribuciones.

## Multimedia y distribución

La implementación usa NAudio.Wasapi 3.3.0, Vortice.Direct3D11 y MediaFoundation 3.8.3 y SkiaSharp 4.152.1. El inventario registra también SkiaSharp.NativeAssets.Linux y WebAssembly 3.119.4-preview.1.1. No deben sustituirse estas versiones por las del wrapper al preparar avisos.

H.264/AVC requiere una evaluación de patentes separada según territorios, distribución, uso y codificador efectivo. Las llamadas a Media Foundation o hardware no prueban exención universal ni permiten concluir que existan regalías exigibles. Solicitar revisión especializada antes de afirmar una cobertura comercial. La búsqueda dirigida de FFmpeg, x264 y OpenH264 no aportó evidencia de integración, pero no sustituye inspeccionar binarios finales.

El instalador copia recursivamente el directorio de publicación y ejecuta Configure-LanScreenShareSetup.ps1. No contiene una configuración explícita LicenseFile. Es necesario preparar LICENSE, avisos completos y fuente correspondiente con scripts y versiones reproducibles cuando se resuelvan los impedimentos. La oferta de fuente debe corresponder al binario ejecutado. Para los supuestos de la sección 13 de AGPL, debe ser visible a los usuarios que interactúan remotamente con la versión modificada. Un enlace genérico a la rama principal no acredita esa correspondencia.

## Fuentes y limitaciones

Los nuspec de la caché local de NuGet y los enlaces oficiales por versión están en el inventario. Se intentó consultar [AGPL oficial](https://www.gnu.org/licenses/agpl-3.0.html) y la [lista GNU](https://www.gnu.org/licenses/license-list.html), pero el navegador de fuentes devolvió errores. No se verificaron todos los textos incorporados ni se generó un expediente de hashes de los paquetes. Las clasificaciones de metadatos son preliminares.

No se completó la investigación de procedencia de recursos gráficos, documentación y fragmentos copiados manualmente. Tampoco se auditó cada release externo. Estos límites impiden presentar este informe como una auditoría jurídica integral cerrada.

## Acciones pendientes y punto de control

1. Resolver los términos de DiagnosticsSupport, System.Reflection.Metadata y los componentes nativos y del controlador.
2. Confirmar procedencia y derechos del código y recursos propios.
3. Generar inventarios por RID y Release, recoger textos completos y revisar el instalador final.
4. Tras resolver lo anterior, adoptar AGPL-3.0-only, completar README, CONTRIBUTING, CONTRIBUTORS, avisos, metadatos, oferta de fuente e instaladores y registrar el ADR con numeración disponible.
5. Proponer CI que compare inventarios y señale licencias desconocidas para revisión humana, sin rechazos basados exclusivamente en nombres.

Se detuvo la adopción conforme al punto de control solicitado. No se creó LICENSE, no se declaró adoptada AGPL ni se modificó código funcional. En la ampliación se publicó correctamente Desktop Release win-x64 self-contained. No se ejecutaron pruebas unitarias ni el instalador completo. La validación funcional de la futura adopción permanece pendiente.





## Alternativa técnica implementada en `main` (29 de diciembre de 2026)

La [evaluación de Skia sin DNG](SKIA-WITHOUT-DNG-ASSESSMENT.md) identificó una vía viable sobre el grafo de construcción, y el [prototipo aislado validado en Windows x64](SKIA-WITHOUT-DNG-VALIDATION.md) confirmó paridad de ABI (`990/990` símbolos), ausencia de DNG/PIEX y funcionamiento completo de `LanScreenShare`. El 29 de diciembre de 2026 se integró formalmente esta solución en `main` mediante el [PR #60](https://github.com/ginobermudez76/LanScreenShare/pull/60) (commit `16e79ee`):

- **Release inmutable y *Corresponding Source***: el workflow `.github/workflows/build-skia-nodng.yml` (`run 52540121000` en `main`) compiló `mono/skia@723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e` sin `dng_sdk` ni `piex` y publicó [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1) con `skia-nodng-win-x64.zip` (`SHA-256: 25A3EE20302C7A26B2E1AAE9906D8EB73400B2823BD7656A5CB8B4885A1EBEF7`), `libSkiaSharp.dll` (`10.277.376` bytes, `SHA-256: D6E6ED8138A45373CAD86979C4FBF719C219029A219DA962AA871B6601BF5807`, `990/990` exportaciones, `0` insumos/marcadores DNG/PIEX) y `skia-nodng-4.152.1-corresponding-source.tar.gz` (`SHA-256: 2BD386B5DD5E2D6FD044A0478CDFF6DC8C56A21802C2D47A77CCBF37789BACC9`).
- **Sustitución y verificación *fail-closed***: `native/skia-nodng/manifest.json`, `scripts/Install-NoDngSkia.ps1` y `scripts/Verify-NoDngSkia.ps1` bloquean el SHA-256 oficial de NuGet (`3DEEAA66...`), eliminan binarios nativos de otros RIDs, inyectan `licenses/THIRD-PARTY-NOTICES-SKIA-NODNG.txt` (con atribución al *Independent JPEG Group*) y `licenses/skia-nodng-provenance.json`, y están conectados tanto a `installer/Build-Installer.ps1` (tras los tres `dotnet publish` y antes de Inno Setup) como a `.github/workflows/ci.yml` (`desktop-app-release`).

Con ello **queda eliminado el impedimento de Adobe DNG SDK (§5 frente a AGPL §7) en los artefactos Windows x64 distribuidos**. Asimismo, mediante [THIRD-PARTY-NOTICES.md](../../THIRD-PARTY-NOTICES.md), los archivos de `licenses/` y los scripts *fail-closed* `scripts/Stage-ThirdPartyNotices.ps1` y `scripts/Verify-ThirdPartyNotices.ps1` (integrados en `installer/Build-Installer.ps1` y `.github/workflows/ci.yml`), quedaron verificados y empaquetados todos los avisos de terceros restantes (`Avalonia.Angle.Windows.Natives`, `HarfBuzzSharp.NativeAssets.Win32`, las seis variantes `OFL-1.1` de `Inter`, `Virtual Display Driver 25.7.23` y el runtime `.NET 9.0` *self-contained*). Para publicar `LICENSE` (`AGPL-3.0-only`) en la raíz del repositorio restaba recibir la confirmación del contribuidor Rust; una vez confirmada el mismo 29 de diciembre de 2026, **quedó adoptada formalmente `AGPL-3.0-only` en todo el repositorio** (`LICENSE`, `Directory.Build.props`, `Cargo.toml` + 27 crates, `LicenseFile` en Inno Setup, `CONTRIBUTING.md`, `CONTRIBUTORS.md`, `ADR-006` y oferta exacta de código fuente correspondiente en la interfaz gráfica; véase [AGPL-ADOPTION-READINESS.md](AGPL-ADOPTION-READINESS.md)).

