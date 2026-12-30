# ADR-004: Migración de escritorio a Rust + Flutter

* **Estado:** Aceptado (implementación incremental, sin retirar .NET)
* **Fecha:** 2026-12-18
* **Módulos afectados:** solución completa (nuevo workspace `Cargo.toml`, `shared_kernel/`, `contexts/`, `apps/`, `packaging/`)
* **Decisores:** Equipo de Arquitectura de LanScreenShare
* **Relacionado:** issue #50 (plan de migración escritorio), issue #64 (extensión móvil Android/iOS), ADR-001 (seguridad de sesión), ADR-002 (UAC/secure desktop), ADR-007 (arquitectura móvil Android/iOS sobre Rust + UI Flutter adaptativa y congelamiento de `.NET`)

---

## 1. Contexto

La solución actual es C#/.NET 9 + Avalonia. Su build es multiplataforma, pero la
captura y el audio reales solo existen en Windows: fuera de Windows
`CaptureServiceFactory` devuelve `CrossPlatformScreenCaptureService`, que genera
frames JPEG sintéticos, y `AudioServiceFactory` devuelve implementaciones nulas.
Eso significa que "compila en Linux/macOS" no equivale a "funciona" en esas
plataformas.

La issue #50 propone una migración completa a un workspace Rust con Flutter para
la UI de escritorio. Este ADR registra la decisión de producto y fija el marco
para ejecutarla sin romper la versión actual.

## 2. Decisión

1. **Stack objetivo de escritorio:** núcleo de dominio, aplicación y protocolos
   en Rust; presentación de escritorio en Flutter conectada por
   `flutter_rust_bridge`/FFI; adaptadores nativos por sistema operativo.
2. **Plataformas objetivo:** Windows, Linux (X11 y Wayland) y macOS en la iniciativa de paridad de escritorio (`#50`). *Actualización 2026-12-29 ([ADR-007](ADR-007-RUST-FLUTTER-MOBILE-AND-UNIFIED-UI.md)):* se establece el congelamiento funcional de `.NET` más allá de los issues de Windows ya publicados (`#46` y `#47`), se extiende el mismo núcleo Rust a **Android e iOS (Emisor y Visor)** bajo el issue independiente `#64` y se unifica el cliente Flutter como `apps/flutter_client` con *shell* adaptativo para escritorio, tablets y móviles (sin alterar los criterios de salida de escritorio de `#50` y `#58`).
3. **La aplicación .NET no se retira** hasta que la matriz de paridad esté
   aceptada, la migración de usuarios exista y las releases Rust sean
   reproducibles para todos los objetivos soportados. Durante la transición,
   ambos binarios deben interoperar en todos los canales preservados.
4. **El código C# es la especificación de comportamiento.** Las pruebas
   existentes se convierten en vectores de interoperabilidad y pruebas golden
   compartidas; una diferencia funcional debe ser una decisión explícita, no un
   efecto colateral del port.
5. **La estructura del workspace sigue contextos acotados por capacidad de
   producto** (Screaming Architecture) con dependencias hexagonales dentro de
   cada contexto:

   ```text
   Cargo.toml            # workspace virtual
   rust-toolchain.toml   # versión de Rust fijada
   apps/                 # desktop-flutter, windows-secure-host, windows-display-watchdog
   contexts/
     screen_sharing/{domain,app,adapters/...}
     audio/{domain,app,adapters/...}
     device_discovery/{...}
     device_trust/{...}
     remote_control/{...}
     file_transfer/{...}
     wireless_display/{...}
   shared_kernel/        # solo tipos realmente comunes
   network_transport/    # sockets/TLS/mecanismos genéricos, sin reglas de negocio
   packaging/{windows,linux,macos}
   ```

   Regla de dependencias: `<contexto>_app → <contexto>_domain`; los adaptadores
   dependen de los puertos de `app` y, cuando hace falta, de `domain`; la app
   de escritorio compone implementaciones. Ningún contexto importa modelos
   internos de otro.

6. **Toolchain fijada:** Rust `1.100.1`, edición 2024. La versión de Flutter se
   fijará en la Fase 0 antes de crear `apps/desktop-flutter`.

## 3. Política de calidad del código Rust

* `unsafe_code = "forbid"` en todo el workspace.
* `missing_docs = "warn"` y Clippy en modo `pedantic` como base, con excepciones
  puntuales justificadas en el código.
* CI independiente (`rust-ci.yml`) con `cargo fmt --check`,
  `cargo clippy -- -D warnings` y `cargo test`, sin tocar el pipeline .NET.
* Los errores esperables son tipos (`Result`), no pánicos. Las pruebas usan
  relojes y fuentes de identificadores inyectados para ser deterministas.

## 4. Consecuencias

* Se mantienen dos stacks durante un tiempo: coste aceptado a cambio de no
  arriesgar la funcionalidad actual.
* Los adaptadores nativos son trabajo real: Rust no hace portables las APIs de
  captura, audio, entrada, identidad ni pantallas virtuales.
* La captura sintética del build multiplataforma actual **no se porta como si
  fuera captura real**: en Rust una plataforma sin captura implementada debe
  anunciarse como no disponible.
* Los protocolos de cable (`LSS1/LSS2`, `LSA1`, `LSI2`, `LSFT`, discovery UDP y
  signaling) se congelan en la Fase 1 y no cambian durante el port sin un ADR
  nuevo.
