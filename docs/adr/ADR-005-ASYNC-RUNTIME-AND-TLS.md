# ADR-005: Runtime async y TLS para el núcleo Rust

* **Estado:** Aceptado
* **Fecha:** 2026-12-18
* **Módulos afectados:** `network_transport`, contextos con adaptadores de red, `apps/desktop-flutter`
* **Decisores:** Equipo de Arquitectura de LanScreenShare
* **Relacionado:** ADR-004 (migración a Rust + Flutter), issue #50

---

## 1. Contexto

El core Rust ya tiene la lógica de dominio y protocolos portada. Lo que queda
de infraestructura de red (TCP/mTLS en los puertos 5001–5005, UDP de discovery
en 5000) necesita un runtime async y una librería TLS antes de escribir los
adaptadores.

## 2. Decisión

1. **Runtime: `tokio`.**
   - Es el runtime mantenido con mayor ecosistema de red, TLS, señales y
     temporizadores en Rust.
   - `async-std` está descontinuado; su línea de trabajo continúa en `smol`,
     con menos ecosistema para TLS y sockets asíncronos.
   - El dominio no depende del runtime: solo los adaptadores de transporte y
     `network_transport` usan `tokio`. Las reglas puras siguen siendo
     síncronas y testeables sin runtime.

2. **TLS: `rustls` con `tokio-rustls`.**
   - Puro Rust: sin OpenSSL ni dependencias de sistema en Windows, macOS ni
     Linux.
   - Soporta mTLS (certificado de cliente y servidor) y validación
     personalizada, necesaria para el pinning por fingerprint de ADR-001.
   - Interopera con `SslStream` de .NET 9 en TLS 1.2/1.3.
   - `native-tls` queda descartado para el núcleo porque delega en OpenSSL en
     Linux y SChannel/Secure Transport en otros sistemas, con comportamiento
     de validación distinto por plataforma.

3. **Generación/inspección de certificados** (adaptadores de identidad):
   `rcgen` para crear certificados de identidad y `x509-parser` para
   inspeccionarlos; la huella SHA-256 se calcula sobre el DER, igual que en
   .NET.

## 3. Consecuencias

- `network_transport` expone primitivas async genéricas sobre
  `AsyncRead`/`AsyncWrite`; los tests usan `tokio::io::duplex` sin sockets.
- Los adaptadores de socket/TLS serán crates por contexto o de plataforma,
  nunca dependencias del dominio.
- La elección se verifica contra los binarios .NET con las pruebas de
  interoperabilidad por canal que exige la issue #50 antes de retirar .NET.
