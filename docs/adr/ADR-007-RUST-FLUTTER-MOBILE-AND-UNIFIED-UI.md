# ADR-007: Arquitectura Móvil (Android e iOS, Emisor y Visor) sobre Núcleo Rust, UI Flutter Adaptativa y Congelamiento Funcional de `.NET`

* **Estado:** Aceptado
* **Fecha:** 2026-12-29
* **Módulos afectados:** Workspace Rust (`shared_kernel`, `network_transport`, `contexts/*`, futuro `crates/ffi_bridge` y `crates/ios_broadcast_ext`), `apps/flutter_client` (unifica `apps/desktop-flutter`), `.github/workflows/`
* **Decisores:** Gino Maximiliano Bermúdez Santos (Arquitecto Principal)
* **Reemplaza a:** [ADR-003](ADR-003-ANDROID-HOST-AND-VIEWER-ARCHITECTURE.md) (propuesta previa de Android sobre `.NET 10` + `Avalonia UI`)
* **Relacionado:** [ADR-001](ADR-001-SESSION-SECURITY-AND-PAIRING.md) (mTLS y SAS), [ADR-004](ADR-004-RUST-FLUTTER-DESKTOP-MIGRATION.md) (migración a Rust + Flutter), [ADR-005](ADR-005-ASYNC-RUNTIME-AND-TLS.md) (`tokio` + `rustls`), [ADR-006](ADR-006-OPEN-SOURCE-LICENSING-AGPLV3.md) (`AGPL-3.0-only`), issues `#50`, `#54`, `#55`, `#58` y `#64`

---

## 1. Contexto

Con la base hexagonal de 27 crates en Rust ya integrada en `main` (`ADR-004` y `ADR-005`) y el licenciamiento `AGPL-3.0-only` formalizado (`ADR-006`), mantener dos planes paralelos —escritorio migrando a **Rust + Flutter** (`ADR-004`) mientras móvil permanecía planteado sobre **`.NET 10 + Avalonia UI`** (`ADR-003`)— introduciría duplicación completa de protocolos, criptografía, UI y pipelines de distribución, además de impedir el **Modo Emisor de pantalla completa en iOS** (donde las extensiones `ReplayKit` tienen un techo estricto de 50 MB de RAM incompatible con un runtime gestionado pesado).

Adicionalmente, el proyecto establece a partir de esta fecha el cierre de nuevas funcionalidades sobre la base `.NET` existente para concentrar toda la evolución multiplataforma en Rust + Flutter.

---

## 2. Decisiones Arquitectónicas

### 2.1 Congelamiento funcional (*Feature Freeze*) de la solución `.NET`

1. **Alcance cerrado en `.NET` Windows:** La solución C#/`.NET 9` + `Avalonia 12` entra en congelamiento de nuevas funcionalidades. Únicamente se atenderán en `.NET` los dos issues de Pantalla Inalámbrica en Windows ya publicados (**`#46`** y **`#47`**) y eventuales parches críticos de seguridad/estabilidad mientras se completa la paridad de escritorio del issue `#50`.
2. **Todo desarrollo nuevo es en Rust + Flutter:** No se abrirán nuevos issues de producto sobre `.NET` ni se implementará `LanScreenShare.Android` en `.NET`. `ADR-003` pasa a estado **Reemplazado por ADR-007**, conservándose en el repositorio únicamente como referencia documental de las restricciones del sistema operativo Android (API 29–36).

### 2.2 Núcleo compartido en Rust para Android e iOS (Emisor y Visor)

Tanto **Android** (`aarch64-linux-android`, `x86_64-linux-android` para emulador) como **iOS / iPadOS** (`aarch64-apple-ios`, `aarch64-apple-ios-sim`) reutilizarán directamente el núcleo Rust del workspace (`shared_kernel`, `network_transport` con `tokio` + `rustls`, `device_discovery`, `device_trust`, `screen_sharing`, `audio`, `remote_control`, `file_transfer` y `wireless_display`), preservando al **100 % el invariante de protocolos de cable**:

* **UDP `5000`**: descubrimiento LAN + fallback obligatorio de primera clase mediante **conexión manual por IP**.
* **TCP/mTLS `5001` (`LSS1` JPEG / `LSS2` H.264 / `LSS0` / `LSSP`)**: vídeo, control de sesión, permisos en vivo y telemetría ABR.
* **TCP/mTLS `5002` (`LSA1`)**: audio del sistema y micrófono bidireccional.
* **TCP/mTLS `5003` (`LSI2`)**: control remoto y sincronización explícita de portapapeles.
* **TCP/mTLS `5004` (`LSFT`)**: transferencia de archivos en bloques de 64 KB con verificación SHA-256.
* **TCP/mTLS `5005`**: señalización de Pantalla Inalámbrica (permitiendo que **tablets Android, iPads e iPhones** actúen como **monitores inalámbricos extendidos** de un anfitrión de escritorio).

### 2.3 Aplicación Flutter Única con *Shell* Adaptativo (`apps/flutter_client`)

En lugar de mantener dos proyectos Flutter separados (`desktop` y `mobile`) que duplicarían el ~80 % de pantallas, estado y contratos FFI —o un monolito con condicionales `if (isMobile)` mezclados—, se adopta **una única aplicación Flutter (`apps/flutter_client`)** conectada a un crate fachada FFI agnóstico de factor de forma (`crates/ffi_bridge` con `flutter_rust_bridge`):

```mermaid
flowchart TD
    subgraph UI["apps/flutter_client (Unica App Flutter Multiplataforma)"]
        Shell["AdaptiveShell<br/>(< 840 dp: NavigationBar + BottomSheets<br/>>= 840 dp: NavigationRail / Split View)"]
        SharedViews["Flujos Compartidos (~80% UI)<br/>Descubrimiento/IP, Modal SAS 6 digitos,<br/>Dispositivos Confiables, Archivos LSFT,<br/>Ajustes y Licencia AGPL-3.0"]
        DesktopViews["Vistas Ergonomicas Escritorio (~20%)<br/>DesktopViewerView (Hover bar, Pop-out, Mouse Lock 3D)<br/>DesktopHostView (Monitor/HWND, Audio por proceso, VDD/UAC)"]
        TouchViews["Vistas Ergonomicas Tactiles (~20%)<br/>TouchViewerView (Pinch-Zoom, Tactil Directo / Trackpad, Barra Ctrl/Alt/Fn)<br/>MobileHostView (Broadcast SO, Audio interno/Mic, Estado Permisos)"]
        Shell --> SharedViews
        Shell --> DesktopViews
        Shell --> TouchViews
    end

    FFI["crates/ffi_bridge (flutter_rust_bridge)<br/>Comandos tipados + Streams reactivos + Registro Textura GPU"]
    Core["Workspace Rust Compartido<br/>shared_kernel + network_transport (tokio/rustls) + contexts/*"]
    GpuTex["Flutter TextureRegistry (Zero-Copy en Dart)<br/>Windows D3D11 | Linux DMABUF/GL | macOS/iOS CVPixelBuffer Metal | Android SurfaceTexture"]

    SharedViews --> FFI
    DesktopViews --> FFI
    TouchViews --> FFI
    FFI --> Core
    Core --> GpuTex
```

1. **Reutilización adaptativa (~80 % de la UI):** Descubrimiento/IP manual, emparejamiento SAS, gestión de dispositivos confiables y permisos granulares, transferencia de archivos (`LSFT`), configuración y diálogo de licencia/fuente correspondiente (`AGPL §§ 6 y 13`) son compartidos entre Windows, Linux, macOS, Android e iOS/iPadOS. En **iPad y tablets Android** en horizontal (`>= 840 dp`), el *shell* activa automáticamente la navegación expandida y soporta teclado/trackpad físico.
2. **Separación limpia donde diverge la ergonomía (~20 % de la UI):** Las vistas de **Visor** y **Emisor** se dividen en widgets de presentación dedicados (`DesktopViewerView` vs. `TouchViewerView`, `DesktopHostView` vs. `MobileHostView`) que consumen exactamente los mismos controladores/casos de uso del puente FFI, manteniendo **10.00 / 10.00** en CodeScene sin condicionales anidados por plataforma.
3. **Renderizado de vídeo H.264 sin copias por Dart:** Los decodificadores nativos entregan frames decodificados directamente a una textura registrada en `TextureRegistry` de Flutter (`SurfaceTexture` en Android, `CVPixelBuffer` sobre Metal en iOS/macOS, textura D3D11 en Windows, textura GL/DMABUF en Linux). Dart únicamente compone el widget `Texture(textureId: id)`.

---

## 3. Arquitectura Nativa por Plataforma Móvil y Límites Reales del SO

### 3.1 Matriz Honesta de Capacidades Móviles

Siguiendo la regla de `ADR-004` (*una capacidad restringida por el sistema operativo se declara explícitamente como tal, nunca se simula*), la matriz objetivo es:

| Capacidad | Android (API 29–36, `arm64-v8a` principal) | iOS / iPadOS (iOS 16+, `arm64`) |
| :--- | :--- | :--- |
| **Visor: Vídeo H.264 (`LSS2`) + JPEG (`LSS1`)** | Sí (`MediaCodec` hardware -> `SurfaceTexture` GPU) | Sí (`VideoToolbox` `VTDecompressionSession` -> `CVPixelBuffer` Metal) |
| **Visor: Audio (`LSA1`) y Chat de Voz** | Sí (`AAudio` / `Oboe` baja latencia + mic `RECORD_AUDIO`) | Sí (`AVAudioEngine` / Voice-Processing I/O + mic) |
| **Visor: Control Remoto Saliente (`LSI2`)** | Sí (Táctil directo, Trackpad virtual, barra `Ctrl/Alt/Fn`, portapapeles) | Sí (Táctil directo, Trackpad virtual, Magic Keyboard/trackpad en iPad, portapapeles) |
| **Visor: Receptor de Pantalla Inalámbrica (`5005`)** | Sí (convierte teléfono/tablet en monitor extendido del PC) | Sí (convierte iPad/iPhone en monitor extendido del PC) |
| **Transferencia de Archivos (`LSFT`, `5004`)** | Sí (SAF / selector nativo + *Share Sheet*) | Sí (`UIDocumentPicker` / *Files.app* + *Share Sheet*) |
| **Emisor: Captura de Pantalla del Sistema + H.264** | Sí (`ForegroundService` + `MediaProjection` con único `VirtualDisplay` + `MediaCodec`) | Sí (**`ReplayKit` Broadcast Upload Extension** en proceso separado `< 50 MB` enlazado a Rust `staticlib` + `VideoToolbox`) |
| **Emisor: Audio Interno del Sistema + Micrófono** | Sí (`AudioPlaybackCapture` en API 29+, sujeto a política de cada app/DRM, + mic opcional) | Sí (`RPSampleBufferType.audioApp` + `.audioMic` entregados por `ReplayKit`) |
| **Emisor: Control Remoto Entrante (`LSI2`)** | **Opt-in acotado** vía `AccessibilityService` (`dispatchGesture` táctil + `Back`/`Home`/`Recents`; sin inyección en `FLAG_SECURE`/PIN) | **No soportado por política de iOS** (Apple prohíbe inyectar toques/teclas fuera de la app; anuncia siempre `IsRemoteControlAllowed = false`) |

### 3.2 Arquitectura Específica del Modo Emisor en iOS (`ReplayKit` + Rust `< 50 MB`)

En iOS/iPadOS, la aplicación principal es suspendida al pasar a segundo plano y no puede capturar la pantalla global del dispositivo. Apple exige ejecutar un target independiente **`Broadcast Upload Extension`** (`RPBroadcastSampleHandler`) sujeto a un **límite estricto de ~50 MB de memoria RAM**:

```mermaid
sequenceDiagram
    participant App as "apps/flutter_client (Proceso Principal iOS)"
    participant Group as "App Group + Keychain Compartido (group.com.lanscreenshare)"
    participant Picker as "RPSystemBroadcastPickerView (iOS System UI)"
    participant Ext as "Broadcast Upload Extension (Swift + crates/ios_broadcast_ext staticlib)"
    participant Peer as "Visor Remoto LAN (mTLS 5001/5002)"

    App->>Group: "Guarda identidad mTLS, lista de pares confiables y perfil ABR"
    App->>Picker: "Usuario inicia transmision del sistema"
    Picker->>Ext: "Arranca proceso ligero (< 50 MB RAM, sin motor Flutter)"
    Ext->>Group: "Lee identidad mTLS y configuracion; publica estado vía Darwin Notification"
    Ext->>Ext: "Inicia servidor/sesion Rust tokio + rustls (puertos 5001/5002)"
    loop "Frames CMSampleBuffer de ReplayKit"
        Ext->>Ext: "Video: VTCompressionSession (H.264 Baseline, 0 B-frames, Annex-B SPS/PPS)"
        Ext->>Ext: "Audio: .audioApp / .audioMic -> PCM LSA1"
        Ext-->>Peer: "Envia paquetes LSS2 y LSA1 cifrados por mTLS"
    end
```

* **Por qué Rust es decisivo aquí:** `crates/ios_broadcast_ext` compila únicamente `shared_kernel`, `network_transport`, `device_trust`, `screen_sharing` y `audio` como `staticlib` C-ABI sin cargar el motor Flutter ni Dart VM dentro de la extensión, manteniendo una huella de memoria de ~6–10 MB con margen amplio bajo el límite de 50 MB de iOS.

### 3.3 Reglas Heredadas y Validadas para Android (API 29–36)

Se trasladan íntegramente al adaptador nativo Android (Kotlin delgado + JNI/NDK Rust) las invariantes operativas documentadas en `ADR-003`:
1. **Android 14–16 (API 34–36) `ForegroundService` y `MediaProjection`:** Separación estricta de `foregroundServiceType="mediaProjection"` respecto de `"microphone"` (no solicitar tipo micrófono si el usuario no activó micrófono ni concedió `RECORD_AUDIO`), consentimiento de un solo uso por sesión y **reutilización de un único `VirtualDisplay`** ante rotaciones (`VirtualDisplay.resize` + `setSurface` con nuevo encoder `MediaCodec`, sin recrear `VirtualDisplay`).
2. **Almacenamiento seguro de identidad (`#54`):** En Android, clave maestra AES-256-GCM en `AndroidKeyStore` protegiendo la identidad mTLS; en iOS, `Keychain` dentro del *App Group* con `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`.
3. **Identidad de dispositivo independiente de hostname:** Separación estricta entre `DisplayName` visible, `InstallationId` (UUID v4 local) y `PublicKeyFingerprint` (`SHA256:HEX` del certificado ECDSA P-256).

---

## 4. Licenciamiento `AGPL-3.0-only` y Distribución Móvil

1. **Oferta de Fuente Correspondiente en UI Móvil (`AGPL §§ 6 y 13`):** La pantalla compartida de *Acerca de / Licencia* en `apps/flutter_client` mostrará el commit exacto de compilación y el enlace directo al *Corresponding Source* tanto en escritorio como en Android e iOS.
2. **Canales de distribución móvil:**
   * **Android:** Distribución directa mediante APK/AAB firmados en GitHub Releases y tiendas compatibles con `AGPL-3.0-only` (como **F-Droid** y **Google Play**).
   * **iOS:** Dado que los términos estándar del *Apple App Store* imponen restricciones DRM adicionales incompatibles con la redistribución bajo GPLv3/AGPLv3 por terceros cuando hay múltiples titulares de copyright sin excepción explícita, la distribución iOS se verificará inicialmente mediante compilación desde fuente / TestFlight / sideloading compatible, y cualquier publicación futura en el *Apple App Store* requerirá evaluar formalmente términos de tienda y acuerdo expreso de todos los titulares en `CONTRIBUTORS.md`.

---

## 5. Consecuencias e Impacto en el Roadmap

* **Alineación con el Issue `#58` (Escritorio Flutter + FFI):** El proyecto Flutter de `#58` nacerá directamente como `apps/flutter_client` con el *shell* adaptativo y `crates/ffi_bridge` agnóstico de plataforma, manteniendo el alcance de cierre de `#58` acotado a **escritorio (Windows, Linux, macOS)** para no retrasar el retiro futuro de `.NET`.
* **Nuevo Issue `#64` (Móvil Android + iOS):** Agrupa la compilación cruzada móvil del núcleo Rust, `TouchViewerView` / `MobileHostView`, los adaptadores Android (`MediaCodec`, `MediaProjection`, `AAudio`, `AccessibilityService`), los adaptadores iOS (`VideoToolbox`, `AVAudioEngine`, `crates/ios_broadcast_ext` con `ReplayKit`) y el modo receptor de Pantalla Inalámbrica en tablets/iPad.
