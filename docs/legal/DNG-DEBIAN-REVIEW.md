# Fundamento del antecedente Debian sobre DNG

Revisión del 20 de diciembre de 2026. Complementa SKIA-NATIVE-COMPATIBILITY.md.

## Resultado y corrección

**El antecedente localizado no resuelve la compatibilidad con AGPL-3.0-only.** Mi formulación anterior, que atribuía a Debian una posición favorable, fue demasiado amplia. Existe una declaración de compatibilidad en documentación de empaquetado, pero no se encontró una decisión jurídica institucional que la fundamente. El historial público contiene una objeción posterior sin resolución favorable localizada.

Se mantiene **REQUIRES_LEGAL_REVIEW** para la combinación actual con DNG. La nueva evidencia reduce el peso de la afirmación favorable. No demuestra por sí sola que la combinación sea definitivamente incompatible.

## Procedencia de la afirmación

La [revisión SVN 14361, publicada el 11 de abril de 2009](https://alioth-lists-archive.debian.net/pipermail/pkg-kde-commits/2009-April/014171.html), integra cambios de una rama de kipi-plugins. El changelog atribuye a Luka Renko la incorporación de la licencia Adobe al archivo copyright y a Mark Purcell la subida. El diff contiene la declaración de compatibilidad con GPL y explica que no se incluye la documentación restringida. No desarrolla un razonamiento sobre indemnización ni sublicencia.

Este registro acredita que la frase ya existía en 2009, sin demostrar que fuese su primera aparición. La persistencia del texto en [digikam 7.9.0](https://sources.debian.org/src/digikam/4:7.9.0-1/debian/copyright/) no acredita una reevaluación reciente ni identifica una versión concreta de GPL. El único fundamento explícito localizado distingue software de documentación. Una justificación adicional basada en sublicencia sería una hipótesis nuestra, no una conclusión documentada de sus autores.

## Evidencia posterior contradictoria

El [bug Debian #546403](https://bugs.debian.org/cgi-bin/bugreport.cgi?bug=546403), presentado en septiembre de 2009, recoge objeciones a §5 y a otras cláusulas. Lars Wirzenius atribuye las preocupaciones a conversaciones con Joerg Jaspert de ftp-master, algunas privadas. No es una transcripción completa ni una resolución institucional. En 2020 se planteó que el problema había desaparecido, pero se confirmó que DNG seguía presente y el expediente se reasignó a digikam. El registro consultado no contiene una aprobación jurídica de cierre. El [listado de bugs de digikam](https://bugs.debian.org/cgi-bin/pkgreport.cgi?pkg=digikam%3Bdist%3Dunstable) lo muestra pendiente.

La admisión o permanencia de un paquete en una distribución no sustituye el análisis de sus permisos. Tampoco el estado abierto de un bug constituye un fallo jurídico de incompatibilidad.

## ¿Se podría trasladar un razonamiento GPL a AGPL?

Se compararon las secciones 7, 10 y 12 de GPLv3 y AGPLv3. Son iguales tras normalizar espacios y comillas tipográficas. La [comparación guardada](evidence/gpl-agpl-sections-comparison.json) usa [GPL-3.0-only de SPDX](https://spdx.org/licenses/GPL-3.0-only.html) y el texto oficial AGPL recuperado en la investigación anterior. La descarga GNU de GPL agotó el tiempo de espera y se utilizó SPDX como alternativa documentada.

Por ello, un fundamento sólido que resolviera esta indemnización frente a esas disposiciones de GPLv3 sería pertinente para AGPLv3 en ese mismo punto. La obligación adicional de fuente para interacción remota de AGPL §13 no amplía la excepción de indemnización ni elimina las restricciones de DNG. La autorización de combinación GPLv3/AGPLv3 de §13 tampoco subsana permisos insuficientes de una tercera licencia.

La frase de empaquetado dice GPL sin precisar versión ni desarrollar ese fundamento. No permite saltar a una conclusión AGPL-3.0-only. La designación only fija la versión aplicable y no ofrece recurrir a una hipotética licencia futura que resolviese el conflicto.

## Aplicación a LanScreenShare

La licencia del commit DNG `dbe0a676450d9b8c71bf00688bb306409b779e90` sigue siendo la evidencia primaria de nuestros permisos. Su §1 concede sublicencia sujeta a las condiciones restantes. Su §5 se activa por distribución en un producto comercial y no expresa la limitación causal de AGPL §7(f), relativa a obligaciones contractuales asumidas frente al destinatario.

El fundamento documental encontrado en Debian solo ayuda a separar la documentación restringida del software. No determina si la sublicencia permite que la indemnización amplia deje de alcanzar a los destinatarios ni si se limita a una obligación personal del distribuidor. Esa es la cuestión todavía abierta. No se obtuvo una autorización Adobe que la resuelva.

El binario de LanScreenShare ya aporta evidencia de DNG incorporado. Por tanto, excluir manuales y añadir atribuciones no basta para declarar resuelta la combinación. Tampoco basta que las distribuciones oficiales sean gratuitas, pues la licencia que se quiere adoptar permite redistribución comercial.

## Pregunta revisada para cerrar el punto

> ¿La concesión de sublicencia de §1 del acuerdo DNG auditado permite conceder a destinatarios los derechos AGPL-3.0-only sin imponer la indemnización amplia de §5, y qué obligación conserva el distribuidor frente a Adobe? Debe explicarse su relación con AGPL §§7(f), 10 y 12. La frase favorable de copyright de kipi-plugins no constituye una respuesta fundamentada y el expediente Debian #546403 recoge objeciones pendientes. Si no existe tal permiso, ¿qué autorización adicional del titular sería suficiente para esta combinación?

Esta solicitud queda preparada, sin enviar. Si un permiso adicional no fuera viable, la alternativa técnica sería evaluar una variante de Skia sin DNG y auditarla de nuevo. No se autoriza ni ejecuta automáticamente esa sustitución.

## Verificación y límites

Se consultaron el registro de cambios, el copyright del paquete, el expediente y listado de bugs, además de búsquedas dirigidas en archivos Debian. No se localizó una respuesta pública que solventara la indemnización ni el fundamento jurídico ausente. Esto no prueba que jamás haya existido correspondencia privada u otra evaluación.

La descarga directa del bug devolvió una página de comprobación de acceso, guardada como `debian-bug-download-challenge.html.txt`. No se utilizó como evidencia del expediente ni se intentó resolver la comprobación. El contenido del bug se consultó mediante la herramienta de navegación. La revisión 14361 se conservó como captura de texto HTML legible (`debian-dng-revision-14361.html.txt`). No se ejecutaron compilaciones, pruebas, cambios de dependencias ni comunicaciones externas para esta investigación documental.

## Investigación posterior de sublicencia y resolución técnica

La [revisión de doctrina y fuentes Adobe](DNG-SUBLICENSE-REVIEW.md) identifica un argumento general de Lawrence Rosen que distingue obligaciones del distribuidor y del destinatario, sin constituir un dictamen sobre DNG ni localizar una aclaración de Adobe. Finalmente, el 29 de diciembre de 2026 se eliminó Adobe DNG SDK y Google PIEX de los artefactos Windows x64 distribuidos mediante el [PR #60](https://github.com/ginobermudez76/LanScreenShare/pull/60) (`16e79ee`, release [`skia-nodng-4.152.1-r1`](https://github.com/ginobermudez76/LanScreenShare/releases/tag/skia-nodng-4.152.1-r1)), cerrando este impedimento por exclusión técnica verificada (véase [SKIA-WITHOUT-DNG-VALIDATION.md](SKIA-WITHOUT-DNG-VALIDATION.md)).

