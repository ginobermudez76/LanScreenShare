# Auditoría B de la propuesta Rust

Revisión del 20 de diciembre de 2026. **BLOCKED** para aprobar la incorporación bajo AGPL-3.0-only hasta obtener autorización y cerrar la revisión de textos de terceros. La compatibilidad preliminar de los metadatos no constituye una aprobación del merge.

## Identificación y alcance

[PR #51](https://github.com/ginobermudez76/LanScreenShare/pull/51), autor Yandris Rivera Torres, usuario yan2005dris-afk. Presentado el 18 de diciembre de 2026. Commit auditado `f2ac3af230261ed497c47c69880ddda405b40324`. Base común con main `45e9b66a81c936976bf25d2fcb848580d1bec74e`.

Se descargaron objetos con git fetch de refs/pull/51/head y se leyeron con git show. No se hizo checkout de la rama del contribuidor. El diff comprende 146 archivos y 24.002 inserciones. Se conservan [cambios](evidence/rust-changes.txt), [Cargo.lock](evidence/rust-Cargo.lock), [inventario](evidence/rust-inventory.csv) y [selección de manifiestos](evidence/rust-manifest-integration.txt).

El commit propuesto desciende del HEAD actual. Sus 24 commits exclusivos se atribuyen al contribuidor. Los archivos Rust nuevos no existen en HEAD. Esto descarta su incorporación mediante esos commits en main, sin excluir traducciones o copias manuales no identificadas. No se realizó una comparación semántica exhaustiva ni una búsqueda completa de patch-id.

## Inventario y matriz preliminar

El CSV identifica todas las entradas de Cargo.lock con versiones exactas y consulta la licencia declarada mediante la API de crates.io para paquetes del registro. Las 27 entradas UNKNOWN corresponden al workspace local, cuyos manifiestos no declaran licencia. Las entradas de registro permanecen CONDITIONAL hasta verificar sus textos y componentes incorporados. El lock incluye paquetes que pueden quedar inactivos según target y features, por lo que no constituye una lista de binarios efectivamente redistribuidos.

| Expresión encontrada | Interpretación y alternativa propuesta | Estado |
|---|---|---|
| MIT OR Apache-2.0, Apache-2.0 OR MIT | Elegir MIT y conservar licencia y copyright | COMPATIBLE_WITH_OBLIGATIONS, pendiente de comprobar textos |
| Apache-2.0 OR ISC OR MIT, Unlicense OR MIT | Elegir MIT | COMPATIBLE_WITH_OBLIGATIONS, pendiente de comprobar textos |
| MIT, ISC, BSD-3-Clause | Cumplir la licencia indicada y conservar avisos | COMPATIBLE_WITH_OBLIGATIONS, pendiente de comprobar textos |
| Apache-2.0 | Conservar licencia, NOTICE aplicable y avisos de modificaciones | COMPATIBLE_WITH_OBLIGATIONS, pendiente de comprobar textos |
| Apache-2.0 AND ISC | Cumplir ambas licencias | CONDITIONAL |
| (MIT OR Apache-2.0) AND Unicode-3.0 | Elegir MIT y cumplir además Unicode-3.0 | CONDITIONAL |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | Puede elegirse MIT según el alcance acreditado del texto. WITH modifica la licencia inmediatamente anterior | CONDITIONAL |
| MIT/Apache-2.0 | Notación histórica no normalizada. Comprobar textos antes de convertirla a OR | CONDITIONAL |
| Código local sin licencia declarada | Obtener autorización expresa | UNKNOWN |

AND acumula condiciones, OR permite elegir y WITH incorpora una excepción específica. No se ha asumido compatibilidad por la publicación en crates.io. Estas selecciones son propuestas para la futura distribución, aún no aplicadas a avisos oficiales.

## Arquitectura e interoperabilidad

El workspace tiene 27 miembros y conserva .NET como referencia. No elimina ni sustituye paquetes NuGet en este diff. Añade serde, serde_json, sha2, tokio, rustls, tokio-rustls, rustls-pki-types y dependencias de adaptadores y pruebas, con sus transitivas registradas en el inventario.

La integración descrita entre implementaciones se basa en protocolos de red y formatos compatibles, incluidos JSON, GUID .NET y archivos de dispositivos. No se observó un puente P/Invoke Rust-.NET, ABI C exportada o DLL Rust cargada desde C#. El ADR propuesto contempla Flutter con flutter_rust_bridge/FFI para fases futuras. Esa intención no acredita que Flutter ni ese puente formen parte de este commit.

Los adaptadores windows/windows-core usan COM y Win32 mediante FFI para DXGI, WASAPI y SendInput. El adaptador X11 declara x11rb 0.13 con randr y default-features=false. La separación por procesos o lenguajes requiere evaluar la relación efectiva de los componentes y no elimina automáticamente obligaciones de copyleft.

## Compilación y dependencias especiales

Workspace con resolver 3, edición 2024, rust-version 1.85 y toolchain propuesto 1.100.1. Cargo.lock fija las resoluciones. Los manifiestos contienen dependencias locales path y dependencias condicionadas a Windows. serde derive, macros Tokio y macros Windows implican generación de código. rustls activa ring, std y tls12 con defaults deshabilitados. Deben conservarse las licencias de código nativo y ensamblador incorporado por ring, además de las del wrapper.

No se encontraron build.rs ni .cargo/config.toml propios en el listado del árbol. Esto no descarta build scripts de crates transitivas. No se revisó el contenido completo descargado de esas crates, ni su enlazado estático/dinámico final. No se identificaron fuentes Git en el lock revisado.

Cargo no está disponible en PATH. Se evaluaron cargo metadata y cargo tree como medios para resolver features y targets, y cargo license, cargo deny y cargo about para inventario y avisos. No se instalaron herramientas ni se ejecutaron comandos Cargo o scripts del PR. El inventario estático y la API no sustituyen la futura resolución por target ni la inspección de build scripts transitivos. La CI propuesta ejecuta formato, clippy y pruebas en Linux y Windows, sin reemplazar la publicación .NET.

## Multimedia, redistribución y patentes

Se añaden captura DXGI y X11 y audio WASAPI. Los puertos de encoder y decoder no demuestran una implementación nueva completa de H.264. No se identificó en los manifiestos revisados una dependencia FFmpeg/x264/OpenH264. Verificar nuevamente cuando se implementen los adaptadores multimedia y packaging.

Las llamadas a APIs Windows y los componentes enlazados requieren revisar el artefacto final y las excepciones de sistema aplicables. El uso de H.264 y codificación por hardware o software necesita evaluación territorial y comercial específica. No hay evidencia suficiente para afirmar regalías exigibles ni exención. La compatibilidad del código fuente y la cobertura de patentes son preguntas distintas.

## Conformidad pendiente

No existía LICENSE en la base común. El envío del PR no acredita consentimiento a una licencia adoptada después. Debe obtenerse permiso para todas las aportaciones propias y declarar las de terceros. No se requiere cesión de copyright ni se propone CLA.

Mensaje preparado en español, sin enviar.

> Gracias por tu contribución al PR #51. Estamos preparando la adopción de AGPL-3.0-only en LanScreenShare. ¿Confirmas expresamente que autorizas incorporar y distribuir tus aportaciones del commit f2ac3af230261ed497c47c69880ddda405b40324 bajo GNU Affero General Public License v3.0 exclusivamente, y que dispones de los derechos necesarios? Conservas la titularidad de tus derechos de autor. Indica cualquier código o recurso de terceros y sus permisos. Esta conformidad no supone cesión de derechos ni aprobación técnica del PR. Los cambios posteriores deberán quedar cubiertos por las condiciones de contribución aplicables.

Prepared English message, not sent.

> Thank you for contributing PR #51. We are preparing to adopt AGPL-3.0-only for LanScreenShare. Please expressly confirm that you authorize inclusion and distribution of your contributions at commit f2ac3af230261ed497c47c69880ddda405b40324 under the GNU Affero General Public License version 3 only and that you hold the necessary rights. You retain copyright ownership. Please identify any third-party code or resources and their permissions. This confirmation does not transfer copyright or constitute technical approval of the PR. Later changes must be covered by the applicable contribution terms.

## Recomendaciones previas al merge

Obtener la conformidad y verificar procedencia, revisar textos exactos de crates y componentes nativos, resolver features por plataforma con herramientas disponibles, revisar scripts antes de ejecutarlos y preparar avisos futuros separados. Cuando exista distribución Rust, inventariar sus binarios y ofrecer fuente correspondiente con scripts y permisos aplicables. Reauditar cualquier nuevo commit del PR.

No se modificó THIRD-PARTY-NOTICES.md ni se añadieron dependencias propuestas al producto. No se hizo merge, aprobación, comentario, commit o push. La adopción en main puede continuar cuando se resuelvan los impedimentos propios de la auditoría A, aunque esta propuesta siga pendiente.

## Seguimiento de la implementación actual

La [investigación complementaria](LICENSE-FOLLOWUP.md) resuelve la exclusión de DiagnosticsSupport del Release Windows y la licencia MIT de System.Reflection.Metadata. Sus hallazgos sobre DNG SDK corresponden a SkiaSharp de .NET. No se atribuyen al workspace Rust. La conclusión de esta auditoría B permanece pendiente de conformidad del contribuidor y verificación de las crates.


La [revisión detallada de DNG y Skia](SKIA-NATIVE-COMPATIBILITY.md) corresponde a dependencias nativas .NET. No modifica el inventario ni la conclusión de la propuesta Rust.

## Actualización tras integración en `main` y verificación con Cargo (28 de diciembre de 2026)

El contenido original del PR #51 (`f2ac3af230261ed497c47c69880ddda405b40324`) se dividió e integró en `main` mediante los PRs [#53](https://github.com/ginobermudez76/LanScreenShare/pull/53) (merge `cc3b9e003249a25b7f769bf6724cf29b4fd159fa`, commit base `fad5b02` de Yandris Rivera Torres) y [#52](https://github.com/ginobermudez76/LanScreenShare/pull/52) (merge `67ce051acfb15e100ef635e6c23b5852a44b6e60`, commit base `4786f96` de Yandris Rivera Torres), totalizando 152 archivos entre `45e9b66..67ce051`. Se actualizaron [cambios](evidence/rust-changes.txt), [Cargo.lock](evidence/rust-Cargo.lock) y [selección de manifiestos](evidence/rust-manifest-integration.txt) contra el árbol integrado en `main`.

Con el toolchain `rustc`/`cargo` `1.100.1` (`x86_64-pc-windows-msvc`) ya instalado localmente, se ejecutó `cargo metadata --format-version 1 --locked` sobre el workspace de 27 miembros:

- **Paridad exacta del inventario (`123` paquetes)**: no se añadió ninguna crate externa nueva respecto al `Cargo.lock` auditado del PR #51 (`27` crates locales + `96` crates del registro `crates.io`). La comparación directa contra los manifiestos `Cargo.toml` descargados en caché arrojó **0 discrepancias** respecto a las expresiones SPDX registradas en [rust-inventory.csv](evidence/rust-inventory.csv).
- **Cambios de aristas internas en manifiestos**: los únicos ajustes en dependencias durante la revisión técnica fueron promover `x509-parser = "0.16"` (ya presente en el `Cargo.lock` original como dependencia de desarrollo de `network_transport`, bajo `MIT OR Apache-2.0`) a dependencia normal de `device_trust_identity` para validar certificados X.509/SPKI al cargar o guardar identidad, activar la feature `"time"` de `tokio` en `network_transport` para el límite de handshake mTLS de 10 s y enlazar `shared_kernel` en `device_discovery_network`.
- **Inspección de `build.rs` transitivos**: ninguna de las 27 crates propias contiene `build.rs`. De las 96 crates externas, 22 declaran target `custom-build` (`generic-array`, `libc`, `num-traits`, `oid-registry`, `proc-macro2`, `quote`, `ring`, `rustix`, `rustls`, `serde`, `serde_core`, `serde_json`, `thiserror`, `zmij` y las 8 variantes `windows_*`). Solo `ring 0.17.14` (`Apache-2.0 AND ISC`) compila código C/ensamblador nativo mediante `cc`; las crates `windows_*` enlazan bibliotecas de importación de APIs del sistema Windows y el resto únicamente detecta capacidades de `rustc`/target.
- **Estado legal y cierre de adopción `AGPL-3.0-only` (29 de diciembre de 2026)**: confirmada la conformidad del autor de los commits `fad5b02` y `4786f96` (registrada en [`CONTRIBUTORS.md`](../../CONTRIBUTORS.md)), se declaró formalmente `license = "AGPL-3.0-only"` en `[workspace.package]` de [`Cargo.toml`](../../Cargo.toml) y `license.workspace = true` en los 27 manifiestos del workspace junto con [`LICENSE`](../../LICENSE) en la raíz del repositorio y [`THIRD-PARTY-NOTICES.md`](../../THIRD-PARTY-NOTICES.md) (véase [AGPL-ADOPTION-READINESS.md](AGPL-ADOPTION-READINESS.md) y `ADR-006`). Cuando se empaqueten futuros binarios compilados desde el workspace Rust, se acompañarán de los textos completos de licencia por target (`ring`, `Apache-2.0`, `MIT`, `ISC`, `BSD-3-Clause`, `Unicode-3.0`).

