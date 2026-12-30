# Investigación complementaria de licencias

Revisión del 20 de diciembre de 2026 sobre el mismo HEAD de la auditoría A. La [investigación detallada posterior](SKIA-NATIVE-COMPATIBILITY.md) precisa DNG §5 frente a AGPL §7 y descarta usar los avisos históricos GIF/LGPL como bloqueo acreditado del target Windows examinado.

## Resultado

**REQUIRES_LEGAL_REVIEW** para aprobar el conjunto distribuible actual. Hay base documental para licenciar el código propio bajo AGPL-3.0-only, sujeto a disponer de sus derechos. La revisión todavía no permite aprobar sin reservas la distribución completa. DiagnosticsSupport deja de ser el impedimento principal del Release Windows comprobado. El punto de control solicitado mantiene pendiente la formalización hasta resolver las condiciones nativas indicadas abajo.

## DiagnosticsSupport 2.2.1

La [FAQ oficial de Avalonia](https://docs.avaloniaui.net/tools/faq) permite compilar proyectos que lo referencian y usar esa referencia en proyectos públicos sin obtener una licencia de Developer Tools. Esto documenta el uso como dependencia de desarrollo. No se encontró una expresión SPDX ni un texto que permita atribuir MIT al paquete. El permiso descrito por la FAQ no acredita todos los derechos de modificación o redistribución de su código.

Se ejecutó correctamente `dotnet publish LanScreenShare.Desktop/LanScreenShare.Desktop.csproj --configuration Release --runtime win-x64 --self-contained true -p:UsePackagedUiAccessManifest=true --output <directorio temporal nuevo>`.

La publicación no contiene DLL de DiagnosticsSupport ni DeveloperTools. En el deps.json subsiste DiagnosticsSupport como entrada con dependencias de logging y memoria, sin runtime, native ni runtimeTargets. Por tanto, la presencia del nombre en deps.json no demuestra redistribución de su implementación. Se conservan [assets de esa entrada](evidence/diagnostics-release-assets.json), [inventario de archivos con SHA-256](evidence/publish-win-x64-files.csv) y [registro de publicación](evidence/publish-release.log). Program.cs limita WithDeveloperTools mediante `#if DEBUG` y el csproj ya excluye assets fuera de Debug.

Clasificación contextual **NOT_APPLICABLE** a compatibilidad del código enlazado en este Release, **CONDITIONAL** para desarrollo conforme a la FAQ y **UNKNOWN** para redistribuir el binario Debug que lo incorpore. No debe marcarse MIT ni aprobarse globalmente por la exclusión de Release. Para distribuir Debug se necesita aclarar sus términos de redistribución y relación con AGPL. No se requiere activar Developer Tools para compilar.

## System.Reflection.Metadata 1.6.0

Se corrigió una omisión de la primera revisión. El paquete local sí contiene LICENSE.TXT MIT y THIRD-PARTY-NOTICES.TXT. Ambos se conservaron en [package-licenses](evidence/package-licenses/). Además se recuperó [LICENSE.TXT del commit indicado por el nuspec](https://github.com/dotnet/corefx/blob/30ab651fcb4354552bd4891619a0bdd81e0ebdbf/LICENSE.TXT). Estado **COMPATIBLE_WITH_OBLIGATIONS**. Conservar copyright, permiso y avisos aplicables cuando se redistribuya. No queda un bloqueo de licencia desconocida para este paquete.

## Inter

El nuspec de Avalonia.Fonts.Inter 12.0.2 declara MIT para el paquete y apunta al commit `eed76fc67ab9dd2b16e75667c23ee2335075dee5`. Se inspeccionó Inter-Regular.ttf de ese commit. Sus metadatos identifican Inter 3.019, copyright 2020 The Inter Project Authors y SIL Open Font License 1.1. Se guardaron [metadatos](evidence/inter-font-metadata.txt) y [licencia de Inter v3.19](evidence/inter-license.txt), obtenida del [repositorio oficial](https://github.com/rsms/inter/blob/v3.19/LICENSE.txt).

La fuente mantiene OFL-1.1 al distribuirse junto al programa. Conservar licencia y copyright, respetar nombres reservados cuando proceda y no vender la fuente por sí sola. La [OFL](https://openfontlicense.org/) permite incluir fuentes en aplicaciones bajo condiciones. No se debe aplicar AGPL al recurso tipográfico ni confundir su licencia con MIT del wrapper. Estado **COMPATIBLE_WITH_OBLIGATIONS** para agregación de la fuente sin modificar. Se inspeccionó Regular, falta cotejar individualmente las otras cinco variantes y el recurso empacado.

## Virtual Display Driver 25.7.23

Se descargó el ZIP exacto utilizado por Build-Installer.ps1, sin ejecutarlo ni instalarlo. SHA-256 `E24210692B442B39AF763536330CE78B423F19342B7A7792C26DE3944E418B3A`, idéntico al valor fijado. El [listado](evidence/vdd-archive.txt) contiene MttVDD.dll, mttvdd.cat, MttVDD.inf y vdd_settings.xml. No incluye LICENSE.

El [LICENSE de la etiqueta 25.7.23](https://github.com/VirtualDrivers/Virtual-Display-Driver/blob/25.7.23/LICENSE), conservado [localmente](evidence/vdd-license.txt), es MIT con copyright 2024 Virtual Display. Se resuelve la licencia declarada del proyecto. Estado **COMPATIBLE_WITH_OBLIGATIONS** para su código bajo MIT, con inclusión obligatoria del texto y copyright en el instalador que redistribuya el controlador. La firma y el hash acreditan identidad de archivo, sin certificar por sí solos todos los derechos de sus componentes. No se reconstruyó el driver ni se examinó su cadena completa de dependencias del WDK.

## Skia, HarfBuzz y ANGLE

Se conservaron los textos completos suministrados por los paquetes en [package-licenses](evidence/package-licenses/) y un [registro de hashes](evidence/license-hashes.csv). ANGLE contiene el texto BSD-3-Clause. System.Reflection.Metadata y wrappers SkiaSharp/HarfBuzzSharp contienen MIT. Los avisos nativos abarcan múltiples componentes, incluyendo variantes de MIT/BSD, Apache, FreeType, GIF con alternativas MPL/GPL/LGPL y libmicrohttpd con LGPL. La mera aparición en un aviso compartido no prueba inclusión en todos los binarios.

Para determinar el alcance se siguió el nuspec de SkiaSharp.NativeAssets.Win32 4.152.1 hasta SkiaSharp `47f1630989b6d4d5c347b01dcfc10f0fb49cce74`, su submódulo Skia `723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e` y DEPS. Los archivos se descargaron como texto y no se ejecutaron.

La [configuración Windows exacta](https://github.com/mono/SkiaSharp/blob/47f1630989b6d4d5c347b01dcfc10f0fb49cce74/native/windows/build.cake) activa `skia_use_dng_sdk=true` y `skia_use_piex=true`. Desactiva HarfBuzz e ICU internos y usa FreeType=false por defecto. La configuración permite argumentos adicionales, de modo que esto es evidencia de receta y no una reproducción binaria certificada. La DLL libHarfBuzzSharp separada conserva sus obligaciones propias.

### DNG SDK

DEPS fija `dbe0a676450d9b8c71bf00688bb306409b779e90`. Se recuperó su [licencia exacta](https://android.googlesource.com/platform/external/dng_sdk/+/dbe0a676450d9b8c71bf00688bb306409b779e90/LICENSE), preservada [localmente](evidence/dng-exact-license.txt).

Permite usar, modificar, distribuir y sublicenciar software, e impone conservación de avisos. La documentación tiene términos distintos, incluida prohibición de modificarla. Su sección 5 exige defensa e indemnización de Adobe en el supuesto de distribución en un producto comercial. No se clasifica automáticamente como incompatible por estas cláusulas. Debe revisarse su alcance en el producto previsto y su coexistencia con las condiciones de AGPL antes de aprobar sin reservas el conjunto. Tampoco corresponde trasladar una restricción comercial genérica a LanScreenShare.

La [licencia de patentes de la especificación DNG](https://www.adobe.com/support/downloads/dng/dng_sdk.html) es un instrumento separado de los permisos del código SDK. No sustituye los avisos ni resuelve patentes de H.264.

### Copyleft y textos compartidos

Para el GIF trilicenciado, OR permite elegir una alternativa, sin eliminar sus condiciones. Si se opta por LGPL-2.1-or-later deben atenderse fuente, modificaciones y requisitos aplicables de enlace/reemplazo del componente. Si se acredita una opción GPL-3.0 mediante la cláusula or-later, debe analizarse el régimen de combinación con AGPL sección 13. MPL-1.1 aislada no debe darse por compatible automáticamente.

FreeType ofrece alternativas y la FTL exige atribución. libmicrohttpd exige revisar su versión, uso real y condiciones LGPL. Se debe cerrar la correspondencia entre los avisos históricos compartidos y el grafo nativo construido, para evitar exigir obligaciones de componentes ausentes o ignorar componentes presentes. No se ha identificado todavía una incompatibilidad definitiva.

## Publicación y validación

La publicación Desktop Release win-x64 self-contained terminó con éxito. El directorio fue nuevo y temporal. No se ejecutaron el programa publicado, instaladores ni scripts de Rust. No se modificaron versiones ni archivos funcionales.

No se encontraron LICENSE ni THIRD-PARTY-NOTICES en ese directorio publicado. Por tanto, copiar los textos a docs/legal/evidence sirve a la auditoría, pero todavía no satisface la entrega de avisos al destinatario. Es necesario incluirlos en el flujo real de publicación e instalador después de resolver el punto de control. Esta prueba no reproduce las tres publicaciones sucesivas y la compilación Inno Setup del instalador completo.

No se ejecutaron pruebas unitarias en esta ampliación documental. El informe anterior describía correctamente que aún no había compilación en aquella revisión. Ahora existe una publicación comprobada, sin convertirla en validación del instalador final ni de todos los RID.

## Decisiones pendientes concretas

1. Resolver con revisión jurídica el alcance de DNG SDK para las distribuciones previstas y verificar el cumplimiento de los componentes copyleft efectivamente incorporados.
2. Completar correspondencia de componentes nativos por plataforma y los avisos del runtime self-contained. El resultado win-x64 no certifica Linux o macOS.
3. Preparar avisos completos y su inclusión efectiva en distribuciones, conservando las licencias individuales.
4. Mantener DiagnosticsSupport fuera de distribuciones aprobadas hasta disponer de permiso suficiente si se pretende distribuir Debug.

No se precisa autorización para continuar las comprobaciones de lectura. Contactar a Avalonia, Adobe o cualquier contribuidor requiere autorización para enviar mensajes. No se envió ninguno. La confirmación de procedencia de aportaciones propias y recursos sigue siendo una declaración del titular que no puede sustituirse por un registro de autores Git.


## Revisión del antecedente Debian

La [investigación de origen y controversia](DNG-DEBIAN-REVIEW.md) documenta que la afirmación favorable del copyright del paquete no constituye una aprobación institucional. No se encontró un fundamento público que resuelva DNG §5 frente a AGPL §7(f). Se mantiene REQUIRES_LEGAL_REVIEW.


## Investigación posterior de sublicencia

La [revisión de doctrina y fuentes Adobe](DNG-SUBLICENSE-REVIEW.md) identifica un argumento general de Lawrence Rosen que distingue obligaciones del distribuidor y del destinatario. No es un dictamen sobre DNG. No se localizó una aclaración Adobe que permita cerrar la compatibilidad del acuerdo auditado. Se preparó una consulta específica, sin enviarla.

## Resolución técnica del impedimento DNG en `main` (29 de diciembre de 2026)

Mediante el [PR #60](https://github.com/ginobermudez76/LanScreenShare/pull/60) (`16e79ee`) se sustituyó en el pipeline de CI y del instalador Inno Setup (`win-x64`) el binario oficial `libSkiaSharp.dll` de NuGet por una compilación limpia sin DNG ni PIEX publicada en [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1) (`SHA-256: D6E6ED8138A45373CAD86979C4FBF719C219029A219DA962AA871B6601BF5807`), acompañada de su archivo de *Corresponding Source* (`skia-nodng-4.152.1-corresponding-source.tar.gz`), avisos completos en `licenses/THIRD-PARTY-NOTICES-SKIA-NODNG.txt` y verificación *fail-closed* (`scripts/Verify-NoDngSkia.ps1`). La cuestión jurídica de DNG SDK deja de aplicar a los binarios `win-x64` producidos por el repositorio. A continuación se verificaron individualmente las seis variantes `.ttf` embebidas en `Avalonia.Fonts.Inter 12.0.2` (`Inter-Thin`, `Inter-Light`, `Inter-Regular`, `Inter-Medium`, `Inter-SemiBold`, `Inter-Bold`, todas bajo `OFL-1.1`), la receta Direct3D de `Avalonia.Angle.Windows.Natives 2.1.25547.20250602` (`AvaloniaUI/angle@cb8b4e1307a9d8f5ff56b8c5973bea4158ffead8`, `BSD-3-Clause` + `xxHash 0.8.2` `BSD-2-Clause` + cabeceras Khronos `MIT`), la receta de `HarfBuzzSharp.NativeAssets.Win32 8.3.1.3` (`harfbuzz@be97e9d678017d4ec66625fa2b17ef3485552cad`, `"Old MIT"`), `Virtual Display Driver 25.7.23` (`MIT`) y los avisos del runtime `.NET 9.0` (`Microsoft.NETCore.App.Runtime.win-x64`), automatizando su entrega y verificación *fail-closed* mediante `scripts/Stage-ThirdPartyNotices.ps1` y `scripts/Verify-ThirdPartyNotices.ps1`. Confirmada posteriormente el mismo 29 de diciembre de 2026 la conformidad del contribuidor Rust, se activó formalmente `LICENSE` (`AGPL-3.0-only`) en todo el repositorio conforme al registro de cierre en [AGPL-ADOPTION-READINESS.md](AGPL-ADOPTION-READINESS.md) y `ADR-006`.

