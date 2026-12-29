# Sublicencia de DNG SDK e indemnización de destinatarios

Revisión del 20 de diciembre de 2026 sobre DNG SDK `dbe0a676450d9b8c71bf00688bb306409b779e90`, incorporado por SkiaSharp.NativeAssets.Win32 4.152.1.

## Conclusión

**No se encontró una aclaración de Adobe ni una interpretación jurídica específica del acuerdo auditado que permita afirmar que la sublicencia AGPL-3.0-only elimina la indemnización para todos los destinatarios.** Sí existe un argumento jurídico general favorable a separar las obligaciones del sublicenciante y del sublicenciatario. Su aplicación a DNG sigue sin acreditarse.

Se mantiene **REQUIRES_LEGAL_REVIEW**. Esto expresa una insuficiencia concreta de autorización e interpretación para aprobar la combinación, sin afirmar una incompatibilidad definitiva. No basta añadir avisos ni declarar unilateralmente que Adobe renuncia a §5.

## Fuentes jurídicas localizadas

Lawrence Rosen, en *Open Source Licensing*, capítulo 10, página impresa 249, analiza la Academic Free License. Sostiene que, en el supuesto contractual que examina, sus condiciones no pasan automáticamente al destinatario de una sublicencia si la licencia original no exige ese traslado. Reconoce incertidumbre para permisos basados exclusivamente en copyright. Es doctrina favorable por analogía, anterior a AGPLv3 y relativa a otra licencia, no un dictamen sobre DNG. [Capítulo 10](https://www.rosenlaw.com/pdf-files/Rosen_Ch10.pdf).

El mismo autor explica en las páginas 88–89 que la sublicencia puede emplear términos distintos, pero debe respetar los límites de los derechos recibidos y las condiciones obligatorias del permiso original. Esto impide convertir la palabra sublicencia en una autorización universal para suprimir condiciones. [Capítulo 5](https://www.rosenlaw.com/pdf-files/Rosen_Ch05.pdf).

Emily R. Lowe y Morgan Oksana Dudkewitz, de Morgan Lewis, distinguen en una guía de redacción el permiso de sublicenciar, las cláusulas que deben trasladarse, la terminación y el control de documentos. Su análisis muestra que son cuestiones que deben resolverse en el contrato. Sus recomendaciones para redactar futuros contratos no son reglas que podamos insertar en DNG ni una interpretación de Adobe. [Artículo del 11 de julio de 2019](https://www.lexology.com/library/detail.aspx?g=86f1a6ca-f487-4ecf-9907-a96af1977353).

No se localizó sentencia, dictamen identificable de un abogado sobre este acuerdo DNG, ni interpretación oficial FSF/Adobe que cierre el punto. Las búsquedas sin resultado no demuestran que no exista correspondencia privada.

## Qué aclara Adobe y qué no

La [página histórica oficial del acuerdo DNG](https://www.adobe.com/support/downloads/dng/dng_sdk_eula_mac.html) confirma las disposiciones relevantes del texto auditado. No añade una excepción AGPL ni explica el alcance de la sublicencia. Su §9 exige consentimiento escrito de representante autorizado para variaciones del acuerdo. Una interpretación jurídica del texto existente y una modificación de sus condiciones son vías distintas. La exigencia de firma se refiere a la segunda, sin convertir cualquier investigación o lectura en una solicitud obligatoria de permiso.

La [consulta sobre licenciamiento de SDK 1.7.1](https://community.adobe.com/questions-563/adobe-dng-sdk-terms-of-use-licensing-182173) contiene preguntas de participantes y relatos de dificultades para obtener términos. La [consulta sobre integración en Darktable](https://community.adobe.com/questions-563/use-adobe-dng-sdk-in-darktable-get-official-confirmation-1642356) no mostraba respuestas en la página consultada. Ninguna aporta aprobación de un representante autorizado. Son versiones o integraciones distintas y no sustituyen el acuerdo del commit auditado.

La licencia de patentes de la especificación DNG, publicada en la página de descargas, tampoco determina si las obligaciones contractuales de su SDK se trasladan a sublicenciatarios.

## Argumento favorable y límite de la inferencia

El argumento favorable sería el siguiente. Adobe concede expresamente sublicencia en §1, y §5 formula una obligación para quien distribuye comercialmente. No aparece una instrucción explícita que ordene reproducir §5 como compromiso contractual separado en cada sublicencia. Podría sostenerse que el distribuidor asume esa obligación ante Adobe y concede al destinatario derechos diferentes, dentro de la autorización recibida.

Esta es una interpretación posible, no una conclusión demostrada. El acuerdo también condiciona la concesión a las demás cláusulas, vincula distintas formas de uso y distribución a aceptación, conserva avisos y reserva derechos no concedidos. No se estableció si esas disposiciones permiten la separación propuesta o hacen que los posteriores distribuidores queden sujetos directamente a §5. La falta de una cláusula explícita de traslado no decide por sí sola el resultado.

| Cuestión | Estado de la evidencia |
|---|---|
| ¿Existe permiso expreso de sublicencia? | Sí, en DNG §1 |
| ¿Ese permiso dice expresamente que puede suprimirse §5 para destinatarios? | No |
| ¿§5 obliga por igual a quien solo recibe o ejecuta y a quien distribuye comercialmente? | Su supuesto expreso es la distribución en producto comercial. No debe atribuirse esa obligación automáticamente a todo usuario |
| ¿Puede quedar la obligación solo en el distribuidor inicial? | Hipótesis jurídica plausible, sin acreditación específica para DNG |
| ¿Hay renuncia o excepción Adobe aplicable al commit auditado? | No localizada |
| ¿Puede el mantenedor conceder una exención sobre derechos de Adobe? | Solo dentro de derechos efectivamente recibidos, que es el punto pendiente |

## Aplicación a AGPL-3.0-only

La investigación anterior comprobó la coincidencia de las disposiciones relevantes de GPLv3 y AGPLv3. Para el producto previsto no basta que un destinatario pueda usar una copia. Deben estar cubiertas la modificación y redistribución, también comercial, por destinatarios sucesivos.

Si un destinatario obtiene derechos suficientes y libres de la indemnización amplia mediante una sublicencia válida, el argumento favorable merece evaluación. Si su redistribución activa necesariamente esa indemnización por el acuerdo Adobe, sigue existiendo la tensión con AGPL §7(f) y la prohibición de restricciones adicionales. Debe verificarse asimismo cómo encaja la cadena de permisos con la licencia automática a destinatarios de AGPL §10 y qué ocurre al terminar el permiso del distribuidor bajo DNG §7.

No se puede resolver la tensión ocultando la licencia Adobe, llamando MIT al SDK, ofreciendo AGPL solo para usos no comerciales ni haciendo que el usuario acepte una obligación adicional incompatible. Tampoco se presume que el maintainer pueda absorber jurídicamente todas las obligaciones futuras con una frase en README.

## Evidencia adicional del proveedor intermedio

El [METADATA del commit exacto](https://android.googlesource.com/platform/external/dng_sdk/+/dbe0a676450d9b8c71bf00688bb306409b779e90/METADATA), conservado en [evidence/dng-exact-METADATA.txt](evidence/dng-exact-METADATA.txt), clasifica el acuerdo como BY_EXCEPTION_ONLY dentro del repositorio de Google. Es evidencia de tratamiento especial interno, sin probar incompatibilidad AGPL, permiso adicional de Adobe ni una obligación de LanScreenShare de contactar a Google. No se traslada esa instrucción externa a nuestro flujo de trabajo.

## Solicitud concreta preparada, sin enviar

La consulta debería dirigirse a quien pueda interpretar o autorizar los derechos de Adobe sobre el SDK, identificando el commit y adjuntando su acuerdo. No se identificó en las fuentes revisadas una dirección pública específica y verificada para conceder este permiso. No se enviaron mensajes ni se presupuso que soporte general pueda modificar la licencia.

> We are auditing LanScreenShare for distribution under AGPL-3.0-only. SkiaSharp.NativeAssets.Win32 4.152.1 incorporates Adobe DNG SDK from Android commit dbe0a676450d9b8c71bf00688bb306409b779e90. Please confirm whether the sublicensing grant in section 1 permits distribution of that SDK as part of the combined work under AGPL-3.0-only without requiring recipients, including subsequent commercial redistributors, to assume section 5 indemnification toward Adobe. Would that obligation remain solely with our distribution entity, and what rights would recipients retain if our underlying license terminated? We will preserve the applicable notices and SDK license. If the existing agreement does not permit this arrangement, could an authorized Adobe representative grant a written additional permission for the identified code and subsequent redistribution of that code, including modified versions? This request concerns SDK copyright permissions, separately from the DNG specification patent license.

Una respuesta útil debe cubrir el código identificado, destinatarios sucesivos, modificaciones y distribución comercial. Una respuesta genérica que permita usar el SDK no resuelve esos extremos. Si se concede un permiso nuevo, conservar su texto, emisor autorizado, alcance y condiciones antes de aplicarlo al producto.

## Resultado para la auditoría y cierre por sustitución técnica (29 de diciembre de 2026)

La doctrina localizada mejoró el argumento favorable y permitió dejar preparada una consulta precisa, sin bastar por sí sola para aprobar la redistribución del SDK de Adobe bajo `AGPL-3.0-only`. El 29 de diciembre de 2026 el proyecto optó por eliminar de raíz el componente conflictivo en lugar de depender de una excepción o interpretación sobre DNG §5: mediante el [PR #60](https://github.com/ginobermudez76/LanScreenShare/pull/60) (`16e79ee`) y el release [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1), todos los artefactos Windows x64 distribuidos por CI y por el instalador sustituyen y verifican de forma *fail-closed* `libSkiaSharp.dll` por una compilación limpia sin Adobe DNG SDK ni Google PIEX (véase [SKIA-WITHOUT-DNG-VALIDATION.md](SKIA-WITHOUT-DNG-VALIDATION.md)). Por ello no fue necesario remitir la consulta a Adobe; este documento se conserva como respaldo histórico de la decisión arquitectónica.
