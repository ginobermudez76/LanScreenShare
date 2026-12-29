# Evaluación de una compilación Skia sin DNG

Revisión del 20 de diciembre de 2026 del análisis externo aportado por el propietario. Solo evaluación documental, sin modificar dependencias ni compilar una variante nativa.

## Conclusión

La propuesta es técnicamente viable según los archivos de construcción revisados y merece una prueba aislada. No se identifica una función de LanScreenShare que necesite decodificar RAW fotográfico. La ausencia de regresiones y la sustitución compatible de la DLL son expectativas fundamentadas, todavía no resultados de pruebas.

Eliminar efectivamente DNG de los artefactos distribuidos retiraría la cuestión de su indemnización de esos artefactos. No aprueba por sí solo todas las dependencias ni cambia la situación del binario oficial actual, que sigue incorporándolo. No se rebaja todavía el estado de la auditoría A.

## Lo que se confirmó

El target `raw` del [BUILD.gn exacto](evidence/native-BUILD.gn) depende conjuntamente de DNG, libjpeg y piex. Su habilitación requiere `skia_use_dng_sdk`, `skia_use_libjpeg_turbo_decode` y `skia_use_piex`. Desactivar DNG deshabilita ese target en la configuración examinada, manteniendo disponibles los targets JPEG separados. Desactivar piex también es razonable para retirar el componente asociado que ya no se necesita.

La receta Windows de SkiaSharp fuerza actualmente DNG y piex a true. Debe registrarse una modificación o configuración efectiva que establezca ambos en false. No se debe asumir que añadir argumentos contradictorios al final funciona sin comprobar el archivo args.gn resultante.

La interfaz C de [sk_codec.cpp del commit auditado](https://raw.githubusercontent.com/mono/skia/723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e/src/c/sk_codec.cpp) contiene operaciones genéricas de codecs. Esto favorece la expectativa de conservar la API, sin demostrar igualdad de todas las exportaciones, ABI o comportamiento de una DLL aún no construida.

## Impacto esperado en LanScreenShare

| Función | Evidencia local | Evaluación |
|---|---|---|
| Captura y escalado | ScreenCaptureServiceBase.PrepareResizedBitmap y adaptadores DXGI/GDI trabajan con bitmaps y BGRA | No se identifica dependencia de RAW. Validar captura, escalado y tamaños |
| Cursor | CursorSpriteRenderer construye y compone bitmaps | No se identifica dependencia de RAW. Validar transparencia y composición |
| Video JPEG | EncodeJpeg usa Jpeg y RenderJpegFrame crea un Bitmap desde los bytes recibidos | Mantener libjpeg y probar ida y vuelta |
| Video H.264 | Media Foundation codifica y el visor usa WriteableBitmap con BGRA | DNG no participa en la ruta revisada. Validar integración visual |
| Transferencia de archivos | El selector entrega rutas a SendFileToPeerAsync | Transferir un archivo DNG no implica decodificarlo. Esa transferencia debería seguir funcionando |
| UI Avalonia | Consume la biblioteca gráfica y fuentes | Prueba de arranque, texto y renderizado necesaria aunque no se cambie C# |
| Apertura RAW mediante Skia | El target RAW quedaría desactivado | Se pierde esa capacidad. No afirmar una lista exhaustiva de extensiones o errores devueltos sin pruebas |

La evaluación original de impacto nulo debe formularse como ausencia de uso identificado y expectativa de no afectar las funciones actuales. No es una garantía de funcionamiento.

## Correcciones al análisis externo

1. **ABI pendiente de comprobar.** Usar el mismo commit reduce el riesgo. Hay que comparar exportaciones y validar carga y llamadas con SkiaSharp 4.152.1 y Avalonia 12.0.2. Una tabla idéntica de símbolos tampoco basta por sí sola para demostrar todo el comportamiento ABI.
2. **DEPS y enlace son distintos.** Deshabilitar el target es lo que evita incorporarlo. Retirar DNG y piex de la sincronización DEPS puede evitar descargas y simplificar la distribución de fuentes, pero no debe presentarse como condición técnica universal. Si se distribuye una copia de sus fuentes, conservaría sus obligaciones aunque no se enlace.
3. **Excepciones y RTTI.** Se eliminan los targets que los requieren para DNG. No se demuestra que toda la DLL deje de usar excepciones o RTTI. La receta Windows mantiene `/EHsc` en flags globales.
4. **Coste sin medir.** La estimación de 30–60 minutos y el mantenimiento bajo y predecible no se han medido en este entorno. Cambios de toolchain, seguridad y upstream pueden exigir trabajo sustancial.
5. **Reproducibilidad.** `windows-latest` cambia. Fijar commits y registrar versiones de compilador, SDK, herramientas y argumentos es necesario para trazabilidad. No prometer reproducibilidad byte a byte sin ensayos independientes.
6. **Exclusión NuGet pendiente de diseño.** [PackageReference permite controlar assets](https://learn.microsoft.com/en-us/nuget/consume-packages/package-references-in-project-files), pero un ejemplo ExcludeAssets=all no demuestra que ningún target vuelva a copiar la DLL. Hay que inspeccionar restore, assets y publish de todos los ejecutables. Un Update sobre una referencia transitiva que no existe como item directo puede no aplicar el cambio esperado. No se recomienda copiar un fragmento global sin validar su evaluación.
7. **Ubicación del control de empaquetado.** Build-Installer.ps1 publica Desktop, Watchdog y SecureHost sucesivamente en el mismo staging. Allí debe verificarse el resultado después de las tres publicaciones y antes de Inno Setup. Configure-LanScreenShareSetup.ps1 ejecuta configuración durante instalación y no es el lugar principal para evitar que se empaquete la DLL oficial.
8. **Prueba de ausencia.** Que no aparezcan cadenas dng_host o dng_negative es un indicio, no una prueba concluyente. El grafo generado, comandos de enlace, artefactos intermedios y procedencia del binario son evidencia más sólida. Un hash solo prueba identidad con una DLL previamente aprobada.
9. **Estado legal restante.** Las verificaciones pendientes de ANGLE, HarfBuzz y recursos no deben reclasificarse automáticamente como no bloqueantes. La nueva variante requiere su inventario y cierre correspondiente.

## Propuesta de validación, aún no ejecutada

La primera fase debería ser un prototipo aislado win-x64, sin sustituir paquetes del producto. Mantendría los commits ya auditados y modificaría solo las opciones necesarias para DNG/piex. Su expediente debe registrar parche, toolchain, DEPS efectivos, argumentos GN y logs.

Antes de aceptar el resultado se comprobarían el grafo de dependencias sin DNG, las exportaciones y dependencias de la DLL y su carga con la versión gestionada actual. Las pruebas deben cubrir JPEG, BGRA/escalado, cursor, texto/UI y los modos gráficos utilizados. Una prueba de rechazo RAW confirma la pérdida intencionada de capacidad, sin sustituir la inspección del enlace. No es necesario activar funciones de red o instalar controladores para una primera prueba de codecs y renderizado.

Solo después se diseñaría el empaquetado del binario propio y su integración de manera uniforme en Desktop, Watchdog, SecureHost y pruebas. La validación del instalador debe comprobar que ninguna publicación sobrescribe el artefacto aprobado. Un identificador propio y procedencia explícita evitan confundir el paquete modificado con el binario oficial.

La distribución de fuente correspondiente debe contemplar el código que corresponda al binario y los materiales necesarios para construirlo, no solo un archivo de hashes y enlaces a ramas móviles. Deben conservarse los avisos de los componentes que sigan presentes y documentarse las modificaciones de terceros. Las distribuciones para otros RID requieren una evaluación propia.

## Recomendación

Priorizar una prueba aislada de esta variante es una vía técnica concreta para retirar la cuestión DNG, con impacto funcional esperado limitado a RAW. No se necesita agotar nuevas búsquedas jurídicas para evaluar esa alternativa. La decisión de mantener un binario nativo propio debe tener en cuenta actualizaciones de seguridad, almacenamiento de artefactos, procedencia y validación continua.

La instrucción aportada limita este trabajo a evaluar sin modificar todavía dependencias. En esta revisión no se compiló ni instaló software, no se sustituyó ninguna DLL, no se modificaron csproj, scripts o workflows y no se aceptó la migración Rust. Los únicos cambios son este documento y referencias desde la auditoría.

## Prototipo aislado e integración en `main` (28–29 de diciembre de 2026)

Se ejecutó y validó primero en un entorno temporal aislado la compilación Windows x64 sin DNG ni PIEX descrita arriba; los resultados de ABI (`990/990` símbolos), ausencia de DNG en 4 capas y validación funcional + `261/261` tests se documentan en [SKIA-WITHOUT-DNG-VALIDATION.md](SKIA-WITHOUT-DNG-VALIDATION.md). Posteriormente, el 29 de diciembre de 2026 se integró en `main` mediante el [PR #60](https://github.com/ginobermudez76/LanScreenShare/pull/60) (`16e79ee`) el flujo automatizado en CI (`.github/workflows/build-skia-nodng.yml`), el release inmutable [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1) con su archivo de *Corresponding Source* (`skia-nodng-4.152.1-corresponding-source.tar.gz`) y las compuertas *fail-closed* post-publish (`scripts/Install-NoDngSkia.ps1` y `scripts/Verify-NoDngSkia.ps1`) en `installer/Build-Installer.ps1` y `.github/workflows/ci.yml`.
