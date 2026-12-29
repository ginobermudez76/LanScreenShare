# Compatibilidad de DNG SDK y componentes nativos de Skia

Revisión del 20 de diciembre de 2026. Amplía y precisa LICENSE-FOLLOWUP.md. Alcance principal Windows x64 con SkiaSharp.NativeAssets.Win32 4.152.1. No se extrapola a otras versiones, al PR Rust ni a todos los RID.

## Determinación

**REQUIRES_LEGAL_REVIEW** para la combinación distribuida que incluye DNG. Se identificó una cuestión concreta de compatibilidad. La [investigación del antecedente Debian](DNG-DEBIAN-REVIEW.md) corrige la atribución institucional de la conclusión favorable y documenta una objeción pública pendiente. No se ha demostrado una incompatibilidad definitiva ni existe base suficiente para aprobarla solo incorporando atribuciones.

Los textos obtenidos de los demás componentes revisados permiten su combinación bajo las obligaciones descritas abajo. El GIF histórico con triple licencia y libmicrohttpd no son bloqueos acreditados del binario actual. Los avisos compartidos de NuGet contienen referencias históricas que no equivalen al inventario efectivo de esta versión.

## Evidencia de integración real

La cadena de versiones comprobada es SkiaSharp `47f1630989b6d4d5c347b01dcfc10f0fb49cce74`, Skia `723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e` y DNG `dbe0a676450d9b8c71bf00688bb306409b779e90`.

La receta Windows activa DNG y piex. El target `raw` de BUILD.gn incorpora DNG, libjpeg y piex. El target DNG compila sus fuentes, con `qDNGUseXMP=0`, y depende de libjpeg y zlib. Los [encabezados de `dng_host.cpp` y `dng_host.h`](evidence/dng-source-headers-excerpt.txt) remiten al acuerdo Adobe. La licencia BSD del archivo de construcción de Google no cambia la licencia del SDK.

La DLL publicada contiene `dng_negative::DefloatStage2`, `.?AVdng_host@@` y `.?AVdng_negative@@`. Se extrajeron cadenas sin cargar ni ejecutar el binario. Estos indicios, junto con la receta, acreditan incorporación con mayor fuerza que la mera presencia de un aviso. No constituyen reconstrucción reproducible del paquete. La aplicación puede incorporar código de un decodificador aunque nunca abra archivos DNG.

Los [marcadores](evidence/skia-binary-markers.txt), [target DNG](evidence/native-third_party-dng_sdk-BUILD.gn), [BUILD.gn](evidence/native-BUILD.gn), [opciones GN](evidence/native-gn-skia.gni), [target Wuffs](evidence/native-third_party-wuffs-BUILD.gn) y [grafo DEPS](evidence/skia-native-dependencies.csv) preservan la evidencia.

## DNG SDK frente a AGPL-3.0-only

Se comparó el [acuerdo exacto](evidence/dng-exact-license.txt) con el [texto AGPL oficial recuperado](evidence/agpl-official.txt). El permiso no se debe identificar como MIT, BSD o Adobe-2006 sin correspondencia textual demostrada. Para el inventario se usa `LicenseRef-Adobe-DNG-SDK-audited`, identificador local vinculado a ese texto.

| Disposición DNG | Evaluación | Obligación o cuestión pendiente |
|---|---|---|
| §1, permiso sobre software | Permite uso, modificación, distribución y sublicencia para cualquier propósito | Es evidencia favorable. El permiso está sujeto a las restantes condiciones y no dice expresamente que desaparezcan al sublicenciar |
| §1, documentación | Restringe copias y prohíbe modificar documentación | No presentar manuales Adobe como AGPL. El target compila fuentes, sin acreditar incorporación de manuales. Delimitar documentación si se prepara un archivo de fuente correspondiente |
| §2, avisos | Conservación de avisos de autoría | Compatible en principio con preservación de avisos razonables. Mantener texto y reconocimiento DNG |
| §§3–4, garantías y responsabilidad | Exenciones y límites | AGPL §7(a) contempla diferencias en estas materias. No son por sí solos un impedimento |
| §5, indemnización comercial | Se activa por distribuir en un producto comercial y alcanza reclamaciones derivadas de esa distribución | Su literalidad es más amplia que AGPL §7(f), limitada a responsabilidad impuesta al autor por obligaciones contractuales asumidas frente al destinatario |
| §6, marcas | No autoriza promoción con las marcas de Adobe | Restricciones de marcas y uso promocional de nombres tienen encaje en AGPL §7(d–e) |
| §§7–9 | Terminación, jurisdicción y acuerdo íntegro | Conservar términos y revisar efectos de la sublicencia. No autoriza al mantenedor a editar unilateralmente el acuerdo |

La sección 5 no prohíbe cobrar ni obliga a pagar una regalía fija. Puede crear una obligación económica contingente de defensa e indemnización. Publicar gratuitamente no demuestra que toda distribución, soporte comercial o redistribución posterior quede fuera de su alcance.

AGPL §7 no permite cualquier indemnización. La excepción de §7(f) tiene una condición y un nexo causal concretos. Tampoco permite borrar cláusulas de cualquier licencia externa simplemente por considerarlas restricciones adicionales. Su mecanismo de incorporación mediante relicenciamiento exige un permiso suficiente y que la restricción no sobreviva. El alcance de la sublicencia concedida por DNG §1 es, por tanto, decisivo.

### Antecedente de empaquetado y objeciones

La frase favorable en el copyright de digikam procede de documentación de empaquetado y no aporta un análisis de la indemnización. La [revisión de su origen](DNG-DEBIAN-REVIEW.md) localizó el bug Debian #546403, que recoge objeciones a esa misma cláusula. No debe presentarse el antecedente como una aprobación institucional de Debian ni como fundamento suficiente para AGPL.

### Pregunta que permite cerrar la revisión

Determinar si el permiso de sublicenciar de DNG §1 permite distribuir el código incorporado con los derechos AGPL sin imponer a los destinatarios una indemnización adicional más amplia que §7(f), y qué obligaciones conserva el distribuidor frente a Adobe. Si la indemnización amplia debe imponerse a cada destinatario, existe un conflicto material con las restricciones adicionales de AGPL. Si existe una interpretación o permiso suficiente que permita la combinación, deben documentarse su fundamento y las obligaciones que sobreviven.

Esta cuestión requiere interpretación jurídica o aclaración del titular. La inspección técnica ya no puede resolverla por sí sola. No se exige contratar asesoría por una política inventada. Se aplica el punto de control del encargo ante una restricción de redistribución no resuelta.

## Componentes nativos y obligaciones

Se extrajeron 15 entradas activas de DEPS, conservando sus commits. DEPS incluye también dependencias descargables que pueden quedar desactivadas en el target. Los [textos recuperados](evidence/native-licenses/), [resultado de recuperación](evidence/native-license-retrieval.csv) y [hashes](evidence/native-license-hashes.csv) permiten revisar versiones concretas. Las recuperaciones posteriores de LICENSE.md de libjpeg-turbo y Vulkan-Headers complementan el primer CSV.

| Componente | Resultado documental | Obligaciones principales |
|---|---|---|
| Skia | BSD-3-Clause, COMPATIBLE_WITH_OBLIGATIONS | Copyright, condiciones y exención, sin aval promocional |
| Brotli, Expat, D3D12MemoryAllocator, VulkanMemoryAllocator | MIT, COMPATIBLE_WITH_OBLIGATIONS | Conservar texto y copyright en copias o partes sustanciales |
| libwebp | BSD-3-Clause, COMPATIBLE_WITH_OBLIGATIONS | Avisos en fuente y documentación/materiales del binario, sin aval promocional |
| libpng | Licencia PNG, con texto actual y antecedentes en LICENSE, COMPATIBLE_WITH_OBLIGATIONS | Conservar avisos de fuentes, marcar modificaciones y no falsear origen. La atribución de producto que el texto agradece no se convierte en requisito obligatorio |
| zlib | Zlib, COMPATIBLE_WITH_OBLIGATIONS | No falsear origen, marcar fuentes modificadas y conservar avisos en fuentes |
| libjpeg-turbo | IJG y BSD-3-Clause según partes, con código SIMD Zlib, COMPATIBLE_WITH_OBLIGATIONS | Cumplir README.ijg, conservar licencias y reconocer a Independent JPEG Group en documentación de la distribución binaria. La receta usa la API libjpeg |
| piex, SPIRV-Cross | Apache-2.0, COMPATIBLE_WITH_OBLIGATIONS | Licencia, avisos, NOTICE si existe y aplica, identificación de modificaciones y términos de patentes |
| Wuffs | Se verificó la opción Apache-2.0, COMPATIBLE_WITH_OBLIGATIONS | Elegir y documentar esa opción, conservar avisos y requisitos Apache. No se inventa una alternativa no comprobada |
| Vulkan-Headers | Archivo LICENSE.md describe Apache-2.0 y MIT, con alternativa OR para muchos archivos | Preservar las expresiones por archivo. El script parse_dependency.py es MIT. No normalizar todo como AND ni aplicar una alternativa a archivos que no la ofrecen |
| HarfBuzz en DEPS de Skia | Old MIT, desactivado en la receta Windows de Skia | No confundir con libHarfBuzzSharp.dll distribuida por su paquete independiente |
| FreeType en DEPS | Desactivado por defecto en receta Windows | No impone obligaciones al target por aparecer en DEPS. Para targets que lo activen, comprobar la versión y elección de licencia |
| DNG | CONDITIONAL, cuestión específica de §5 y sublicencia | Aviso Adobe, términos íntegros y resolución del punto jurídico anterior |

La fila de HarfBuzz en DEPS no audita automáticamente HarfBuzzSharp.NativeAssets.Win32 8.3.1.3. Su nuspec corresponde a SkiaSharp `2888c737ad016d584c74525e2d35db5097ea8576`, diferente de 4.152.1. Los textos suministrados por ese paquete se conservan en package-licenses. Sigue pendiente cerrar su correspondencia completa con fuentes y configuración, sin mezclar los dos commits.

### Corrección sobre GIF, SDL y libmicrohttpd

El target `wuffs` de esta versión usa SkWuffsCodec.cpp y activa módulos GIF/LZW del archivo generado wuffs-v0.3.c. Las opciones GN activan Wuffs por defecto. No se encontró referencia al decodificador GIF histórico, SDL o libmicrohttpd en los BUILD.gn y DEPS examinados. No se acredita que sus obligaciones GPL/LGPL alcancen este binario.

Se retira su uso como motivo de bloqueo general de este Release. No es una prueba exhaustiva de ausencia en todos los archivos o paquetes. No deben borrarse avisos oficiales compartidos, y cualquier depuración futura exige justificar la correspondencia exacta del artefacto.

## Acciones concretas de cumplimiento

1. Incorporar los textos y avisos aplicables en el directorio de publicación y el instalador, comprobando su presencia en el paquete final. Guardarlos solo en docs/legal/evidence no entrega avisos al usuario.
2. Añadir el reconocimiento de Independent JPEG Group requerido por IJG y el reconocimiento de tecnología DNG, conservando sus textos originales.
3. Preservar copyright y cambios de los componentes Apache, así como NOTICE cuando el componente lo proporcione. Comprobar cabeceras por archivo donde haya licencias distintas.
4. Ofrecer fuente correspondiente de la obra cubierta, con código y materiales de construcción que correspondan al binario. Las bibliotecas enlazadas que formen parte del trabajo deben evaluarse conforme a la definición AGPL de fuente correspondiente y sus excepciones. Un enlace genérico a Skia no documenta por sí solo la correspondencia.
5. Conservar licencias individuales de las dependencias. No marcar el SDK Adobe, las fuentes tipográficas ni todos los avisos como AGPL.
6. Resolver la pregunta jurídica DNG antes de aprobar este binario bajo el alcance solicitado. No se necesita instalar herramientas o modificar dependencias para formularla.

## Opciones si se confirma el conflicto

Puede solicitarse un permiso adicional a Adobe o evaluarse una compilación de Skia sin DNG/RAW y los componentes innecesarios, con pruebas funcionales y nuevo inventario. El encargo no autoriza sustituir ni recompilar dependencias como solución automática y no se hizo tal cambio. No usar una función desde C# no retira su código del binario ya distribuido.

El mantenedor puede licenciar el código del que tenga derechos de forma independiente. Esto no aprueba automáticamente la combinación enlazada con DNG. Conforme al punto de control original, no se formalizó todavía la adopción para el producto actual.

## Solicitud preparada para revisión, sin enviar

> Revisamos LanScreenShare para AGPL-3.0-only. SkiaSharp.NativeAssets.Win32 4.152.1 incorpora DNG SDK del commit dbe0a676450d9b8c71bf00688bb306409b779e90. Su acuerdo concede sublicencia en §1 y exige indemnización por distribución en producto comercial en §5. AGPL §7(f) permite una indemnización más limitada, ligada a responsabilidad contractual asumida frente al destinatario. El copyright de un paquete Debian afirma compatibilidad con GPL sin desarrollar el punto de indemnización, y el expediente #546403 recoge objeciones pendientes. Solicitamos determinar si la sublicencia permite la combinación AGPL sin trasladar una restricción adicional incompatible, qué obligaciones conserva cada distribuidor y si hace falta permiso adicional de Adobe. No proponemos modificar el texto del SDK ni restringir los usos comerciales permitidos por AGPL.

## Validación y límites

Se descargaron textos y archivos de construcción como datos, se inspeccionaron cadenas de la DLL existente y se comprobaron referencias de commits. No se ejecutaron scripts externos, recompilación nativa, cambios funcionales, merge o mensajes. No se repitió la publicación ni las pruebas, ya que esta ampliación modifica documentación y evidencia. No se dispone de una reproducción binaria de Skia, de todos los NOTICE por archivo ni de un cierre completo de todos los RID. Las condiciones de patentes de DNG, JPEG y H.264 siguen siendo cuestiones distintas del permiso de copyright y no se deducen regalías de esta revisión.


## Investigación posterior de sublicencia

La [revisión de doctrina y fuentes Adobe](DNG-SUBLICENSE-REVIEW.md) identifica un argumento general de Lawrence Rosen que distingue obligaciones del distribuidor y del destinatario. No es un dictamen sobre DNG. No se localizó una aclaración Adobe que permita cerrar la compatibilidad del acuerdo auditado. Se mantiene REQUIRES_LEGAL_REVIEW y se preparó una consulta específica, sin enviarla.


## Propuesta sin DNG e integración efectiva en `main` (29 de diciembre de 2026)

Se revisó el análisis sobre una compilación propia en [SKIA-WITHOUT-DNG-ASSESSMENT.md](SKIA-WITHOUT-DNG-ASSESSMENT.md) y se validó primero el prototipo aislado Windows x64 (`990/990` exportaciones C, `0` insumos/marcadores DNG y `261/261` tests en staging aislado), documentado en [SKIA-WITHOUT-DNG-VALIDATION.md](SKIA-WITHOUT-DNG-VALIDATION.md).

El 29 de diciembre de 2026 se integró en `main` mediante el [PR #60](https://github.com/ginobermudez76/LanScreenShare/pull/60) (commit `16e79ee`) la compilación automatizada en GitHub Actions (`.github/workflows/build-skia-nodng.yml`), el release inmutable [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1) (`libSkiaSharp.dll` `SHA-256: D6E6ED8138A45373CAD86979C4FBF719C219029A219DA962AA871B6601BF5807` + `skia-nodng-4.152.1-corresponding-source.tar.gz` `SHA-256: 2BD386B5DD5E2D6FD044A0478CDFF6DC8C56A21802C2D47A77CCBF37789BACC9`) y la inyección/verificación *fail-closed* (`scripts/Install-NoDngSkia.ps1`, `scripts/Verify-NoDngSkia.ps1`, `native/skia-nodng/manifest.json`) tanto en `installer/Build-Installer.ps1` como en `.github/workflows/ci.yml`. Asimismo, cada distribución empaqueta `licenses/THIRD-PARTY-NOTICES-SKIA-NODNG.txt` (cumpliendo la atribución de *Independent JPEG Group* y conservando las licencias de los 11 componentes activos de Skia, sin DNG ni PIEX) y `licenses/skia-nodng-provenance.json`. En consecuencia, **el bloqueo asociado a Adobe DNG SDK queda cerrado por exclusión efectiva del componente en los artefactos Windows x64**, y la correspondencia documental de `HarfBuzzSharp.NativeAssets.Win32 8.3.1.3` (`mono/SkiaSharp@2888c737ad016d584c74525e2d35db5097ea8576` compilando `harfbuzz@be97e9d678017d4ec66625fa2b17ef3485552cad` vía `libHarfBuzzSharp.vcxproj`) junto con los demás avisos globales del producto quedaron consolidados en [THIRD-PARTY-NOTICES.md](../../THIRD-PARTY-NOTICES.md) y `licenses/HARFBUZZSHARP-THIRD-PARTY-NOTICES.txt`.

