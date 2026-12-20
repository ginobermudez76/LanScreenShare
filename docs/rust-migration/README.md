# Migración Rust

Estado del port de LanScreenShare a un workspace Rust (issue #50, ADR-004).
La solución .NET sigue siendo la referencia de comportamiento y no se retira.

## Estructura actual

```text
Cargo.toml                     workspace virtual (resolver 3, edición 2024)
rust-toolchain.toml            Rust 1.100.1 + rustfmt/clippy
shared_kernel/                 ids tipados, ChannelType, Clock, hex, GUID .NET
network_transport/             marcos JSON con longitud BE (sin reglas de negocio)
contexts/
  device_trust/
    domain/                    SAS, permisos, PairedDevice, ActiveSession, tokens,
                               LSAT, handshake, política de escritorio seguro
    app/                       SessionAuthority, TrustedDeviceManager, puertos,
                               almacén en memoria
    adapters/
      json_store/              trusted_devices.json compatible con .NET
      identity/                certificado/clave mTLS con permisos 0600
      network/                 handshake LSAT sobre streams async
  screen_sharing/
    domain/                    StreamTelemetry, AdaptiveBitrateController, LSS codec,
                               modelos de captura
    app/                       puertos de captura, encoder y decoder
    adapters/
      network/                 handshake de sesión y frames LSS del puerto 5001
      x11/                     captura X11 real (x11rb) para Linux
      dxgi/                    captura DXGI Desktop Duplication (Windows)
  audio/
    domain/                    AudioVideoSyncController, LSA1 codec
    app/                       puertos de captura y reproducción
    adapters/
      network/                 I/O de paquetes LSA1 sobre streams async
      wasapi/                  WASAPI loopback y render (Windows)
  remote_control/
    domain/                    RemoteInputMessage, LSI2 codec, InjectedInputTracker
    app/                       puerto del simulador de entrada
    adapters/
      network/                 dispatch del canal de control (LSI2 + LSDC)
      win32/                   SendInput (Windows, comprobado por compilación cruzada)
  file_transfer/
    domain/                    LSFT framing, chunk payloads y DTOs JSON
    adapters/
      network/                 I/O de paquetes LSFT sobre streams async
  wireless_display/
    domain/                    modos, modelos, invitaciones, signaling, LSDC
    app/                       VirtualDisplayCoordinator (máquina de estados)
    adapters/
      network/                 signaling JSON del puerto 5005
  device_discovery/
    domain/                    DeviceInfo y reglas del datagrama UDP
    adapters/
      network/                 sockets UDP de discovery (puerto 5000)
```

Los codecs de protocolo viven en el `domain` de su contexto porque son
contratos puros de bytes; el transporte (TCP/mTLS, sockets) irá en
`adapters/network` cuando se implemente. Es una precisión sobre el boceto de
la issue #50, que agrupa "protocolo y transporte" en el mismo drawer.

Los adaptadores nativos, `apps/desktop-flutter` y `packaging/` se añadirán
cuando cada capacidad tenga su fase.

## Registro de port

| Referencia C# | Destino Rust | Estado | Notas |
|---|---|---|---|
| `Core/Security/SessionId.cs`, `DeviceFingerprint.cs`, `DeviceName.cs`, `ClientIpAddress.cs`, `AttachmentTokenId.cs` | `shared_kernel::ids` | Portado | Newtypes tipados; se preserva la semántica de vacío (blanco vs. vacío) de cada uno. |
| `Core/Security/SessionEnums.cs` (`ChannelType`) | `shared_kernel::channel` | Portado | El resto de enums viven en `device_trust_domain::session`/`token`. |
| `Core/Security/CanonicalSasCalculator.cs` | `device_trust_domain::sas` | Portado | Errores tipados en vez de `ArgumentException`. Se añadió un vector golden verificado con una implementación independiente en Python. |
| `Core/Security/PairedDevice.cs` (`DevicePermissions`, `EffectiveSessionPermissions`) | `device_trust_domain::permissions` | Portado | Bitmask de 4 bits y `IntersectWith` idénticos. |
| `Core/Security/PairedDevice.cs` (`PairedDevice`) | `device_trust_domain::paired_device` | Portado | Ids tipados; fechas como epoch ms (la serialización queda para el adaptador). |
| `Core/Security/ActiveSession.cs` | `device_trust_domain::session` | Portado | Entidad encapsulada (métodos en vez de setters públicos). |
| `Core/Security/ChannelAttachmentToken.cs` | `device_trust_domain::token` | Portado | Incluye `AttachmentStatus`. |
| `Core/Security/SessionAuthority.cs` | `device_trust_app::session_authority` | Portado | Eventos .NET → puerto `SessionObserver` despachado fuera del lock; `GetSession` devuelve snapshot; excepciones esperadas → `Result`. |
| `Core/Services/AdaptiveBitrateController.cs` | `screen_sharing_domain::abr` | Portado | Eventos → `Vec<AbrEvent>`; se conserva el redondeo bancario de `Math.Round`. |
| `Core/Models/StreamTelemetry.cs` | `screen_sharing_domain::telemetry` | Portado | `QualityText`/`QualityColorHex` quedan en Flutter (presentación). |
| `Core/Services/AudioVideoSyncController.cs` | `audio_domain::av_sync` | Portado | Reloj inyectado; `&mut self` (el pipeline lo envuelve en mutex si lo comparte). |
| `Network/Streaming/VideoPacketProtocol.cs` | `screen_sharing_domain::protocol` | Portado | Header LE de 32 bytes (BinaryWriter); vector golden. |
| `Network/Streaming/AudioPacketProtocol.cs` | `audio_domain::protocol` | Portado | Header LE de 28 bytes; `AudioSourceType` preserva valores desconocidos. |
| `Core/Models/RemoteInputMessage.cs` (enums) | `remote_control_domain::input` | Portado | Eventos desconocidos se preservan como `Other(u8)`. |
| `Network/Security/Lsi2ControlPacket.cs` | `remote_control_domain::lsi2` | Portado | Big-endian; errores tipados con los mismos prefijos; redondeo bancario preservado; LSI1 rechazado. |
| `Network/Security/ChannelAttachmentMessage.cs` | `device_trust_domain::channel_attachment` | Portado | GUID en orden de bytes .NET (`Guid.ToByteArray`); vector golden. |
| `Network/Streaming/StreamConnectionHelper.cs` (marcos JSON) | `network_transport::json_frame` | Portado | Validación de longitud BE de 4 bytes y límite máximo; el I/O queda para el adaptador. |
| `Network/Streaming/FileTransferPacket.cs` | `file_transfer_domain::packet` | Portado | Header LSSF de 9 bytes BE, chunk con GUID .NET + offset BE, DTOs JSON con `serde` (PascalCase). |
| `Core/Security/InjectedInputTracker.cs` | `remote_control_domain::injected_input` | Portado | Mutex interno como la referencia; snapshots ordenados para determinismo. |
| `Core/Security/SecureDesktopPolicySanitizer.cs` | `device_trust_domain::secure_desktop_policy` | Portado | Decisión pura + puerto del registro; el adaptador Windows aporta el store. |
| `Core/Security/TrustedDeviceManager.cs` | `device_trust_app::trusted_device` | Portado | Vista estructurada (las etiquetas UI quedan en Flutter); comandos sobre store + `SessionControl`. |
| `Core/Security/IPairedDeviceStore.cs` | `device_trust_app::ports::PairedDeviceStore` | Portado | CRUD completo; `MemoryPairedDeviceStore` como implementación de pruebas/herramientas. |
| `Network/Security/SessionHandshakeMessage.cs` | `device_trust_domain::handshake` | Portado | JSON PascalCase compatible con System.Text.Json; permisos efectivos incluidos. |
| `Core/Display/VirtualDisplayModels.cs` (`VirtualDisplayMode`, validador) | `wireless_display_domain::mode` | Portado | Límites y selección del mejor modo con empate estable. |
| `Core/Display/VirtualDisplayModels.cs` / `VirtualDisplayNetworkModels.cs` (modelos puros) | `wireless_display_domain::models` | Portado | Estados, capacidades, mensajes de control y resultados tipados. |
| `ProjectionInvitationToken` / `ProjectionInvitationStore` | `wireless_display_domain::invitation` | Portado | Errores tipados en vez de strings; consumo único incluso con fingerprint incorrecto (como la referencia). |
| `Network/Security/DisplaySignalingMessage.cs` | `wireless_display_domain::signaling` | Portado | JSON PascalCase compatible; constantes de tipo y error. |
| `Network/Security/DisplayControlPacketProtocol.cs` (LSDC) | `wireless_display_domain::control_packet` | Portado | Header BE de 28 bytes + payload JSON con límite de 4 KiB. |
| `Core/Models/DeviceInfo.cs` (`DeviceInfo`, `DeviceCapabilities`) | `device_discovery_domain::device_info` | Portado | Sin `INotifyPropertyChanged` ni textos UI (van a Flutter). |
| `Network/DiscoveryService.cs` (lógica pura) | `device_discovery_domain::discovery` | Portado | Formatos de payload, filtro de auto-mensajes, IPv4 elegible y cálculo de broadcast; los sockets quedan para el adaptador. |
| `Network/DiscoveryService.cs` (sockets) | `device_discovery_network::udp` | Portado | Sockets UDP de tokio, anuncios de host/pantalla y listener que filtra datagramas. |
| `Core/Security/JsonPairedDeviceStore.cs` | `device_trust_json_store` (adapter) | Portado | Mismo JSON PascalCase que .NET, escrituras atómicas, respaldo de archivos corruptos y `DateTime` ISO-8601 interoperable. |
| `Core/Display/VirtualDisplayCoordinator.cs` | `wireless_display_app::coordinator` | Portado | Máquina de estados síncrona; heartbeat y timeout de reconexión se devuelven como eventos que ejecuta el runtime. |
| `Network/Streaming/StreamConnectionHelper.cs` (async) | `network_transport::async_json_frame` | Portado | Framing sobre `AsyncRead`/`AsyncWrite` con `tokio`; probado con `tokio::io::duplex` sin sockets. |
| `Network/Security/TlsConfigurationHelper.cs` (validación) | `network_transport::tls` | Portado (núcleo) | Reglas ADR-001 §7: vigencia, fuerza de clave RSA/ECDSA, EKU, huella `SHA256:HEX` y autorización vía puerto `PeerTrustPolicy`; la configuración rustls será el adaptador. |
| `Network/Security/TlsConfigurationHelper.cs` (configuración) + `SslStream` mTLS | `network_transport::mtls` | Portado | rustls con verificadores de pinning propios, identidad DER, TCP accept/connect con tokio y prueba loopback real (certificados `rcgen` en runtime, ECDSA P-256, TLS 1.2/1.3). |
| `Tcp*Server`/`Tcp*Client` (handshake `CHANNEL_ATTACH`) | `device_trust_network::attachment` | Portado | LSAT de 37 bytes + byte de estado; el timeout de 10 s lo aplica el llamador con `tokio::time::timeout`. |
| `TcpAudioServer`/`TcpAudioClient` (bucle de paquetes) | `audio_network::channel` | Portado | Header LSA1 de 28 bytes + payload exacto sobre `AsyncRead`/`AsyncWrite`; la orquestación de conexiones queda en la app. |
| `TcpAudioServer` (registro, broadcast, ciclo de vida) | `audio_network::server` | Portado | Registro de clientes, tarea escritora por cliente con cola acotada, broadcast con descarte de clientes saturados y desconexión por sesión terminada. |
| `TcpControlServer`/`TcpControlClient` (dispatch) | `remote_control_network::control_channel` | Portado | Demultiplexa `LSI2` y `LSDC` por magic; portapapeles y selección de fuente llevan payload UTF-8; la autorización por permisos queda en la capa de aplicación. |
| `TcpFileTransferServer`/`TcpFileTransferClient` (framing) | `file_transfer_network::channel` | Portado | Header LSFT de 9 bytes + payloads JSON/binarios; tipos de paquete desconocidos se preservan. |
| `DisplaySignalingServer`/`DisplaySignalingClient` (mensajes) | `wireless_display_network::signaling_channel` | Portado | Marcos JSON con longitud BE y límite de 16 KiB sobre streams async. |
| `TcpStreamServer`/`TcpStreamClient` (handshake de sesión) | `screen_sharing_network::session_handshake` | Portado | `SESSION_OK`/`ERROR`/`PROJECTION_CLAIM` sobre marcos JSON; tokens, fingerprint y permisos efectivos. |
| `TcpStreamServer`/`TcpStreamClient` (frames LSS) | `screen_sharing_network::video_channel` | Portado | Frames `LSS1`/`LSS2`, permisos `LSSP` y fin de flujo `LSS0`; un magic inválido devuelve error en vez de desincronizar el stream (desviación documentada). |
| `Core/Models/CapturedFrame.cs`, `DecodedVideoFrame.cs`, `CaptureSource.cs`, `CaptureProfile.cs` | `screen_sharing_domain::capture` | Portado | Modelos neutros de plataforma; `CaptureSource` conserva sus defaults. |
| `Core/Interfaces/IScreenCaptureService.cs`, `IVideoEncoderService.cs`, `IVideoDecoderService.cs` | `screen_sharing_app::ports` | Portado | Eventos .NET → puerto `CaptureObserver`; errores tipados. |
| `Core/Interfaces/IAudioCaptureService.cs`, `IAudioPlayerService.cs` | `audio_app::ports` | Portado | Captura con observer y reproducción con buffer/volumen/mute. |
| `Core/Interfaces/IInputSimulatorService.cs` | `remote_control_app::ports` | Portado | Inyección, fuente objetivo y liberación de entradas inyectadas. |
| `Core/Services/CrossPlatformScreenCaptureService.cs` (rama Linux) | `screen_sharing_x11` (adapter) | Parcial | Backend X11 real con `x11rb`: enumeración de monitores `RandR` y captura `GetImage` → BGRA con bucle de frames. Validado contra Xvfb en Docker. Wayland/PipeWire pendiente (requiere `pipewire-devel`). |
| `Media/WindowsInputSimulatorService.cs` | `remote_control_win32` (adapter) | Portado (Windows) | `SendInput` para movimiento absoluto/relativo, botones, rueda y teclas; tracking y liberación de entradas inyectadas. El mapeo de coordenadas es puro y se prueba en Linux; el resto se compila y pasa clippy para `x86_64-pc-windows-gnu` y se ejecuta en el job de Windows del CI. |
| `Core/Security/IIdentityKeyStorage.cs` | `device_trust_app::ports::IdentityKeyStorage` | Portado | Material de identidad como DER (certificado + clave PKCS#8). |
| `Core/Security/IdentityCertificateFactory.cs` + `CrossPlatformIdentityKeyStorage.cs` | `device_trust_identity` (adapter) | Parcial | ECDSA P-256 autofirmado con EKU servidor+cliente, persistido en DER con `0600`/`0700` y caché. Pendiente: importar el formato legacy `.pfx.aes` (AES-GCM) y los adaptadores DPAPI/Keychain/keyring. |
| `Media/WasapiAudioCaptureService.cs` + `WasapiAudioPlayerService.cs` | `audio_wasapi` (adapter) | Portado (Windows) | Captura loopback del mix y por árbol de proceso, reproducción con volumen/mute y buffer; conversión de formato en módulo puro probado en Linux. Compilado y clippy-checked para `x86_64-pc-windows-gnu`. |
| `Media/DxgiScreenCaptureService.cs` + `DxgiOutputSelector.cs` (+ cursor/scaling) | `screen_sharing_dxgi` (adapter) | Portado (Windows) | Desktop Duplication con selección de output, cursor compuesto, escalado bilineal y manejo de escritorio seguro. Frames BGRA crudos (la codificación va aparte). 38 pruebas puras en Linux; `check`/`clippy` cruzados para Windows. |

## Pendiente (fases siguientes de la issue #50)

- **Configuración y telemetría (`Core`):** `AppSettings.cs` (persistencia y migración de ajustes/presets) y `StreamTelemetryPacket.cs`.
- **Almacenes nativos de identidad y migración:** `WindowsDpapiIdentityKeyStorage`, Keychain (macOS), keyring (Linux) e importación del formato legacy `.pfx.aes` (AES-GCM) de `CrossPlatformIdentityKeyStorage`.
- **Orquestación completa de servidores/clientes y sesiones de transferencia:** `FileTransferPeerSession` (escritura a disco, sanitización de rutas y ciclo de oferta/aceptación), registro multi-cliente/reconexión en `TcpStreamServer`/`Client`, `TcpControlServer`/`Client`, `TcpAudioClient`, `TcpFileTransferServer`/`Client` y `DisplaySignalingServer`/`Client`, además de `VirtualDisplayProjectionHost`/`VirtualDisplayProjectionReceiver`.
- **Codecs y captura/audio restantes en Windows (`Media`):** `MediaFoundationH264EncoderService`, `MediaFoundationH264DecoderService`, `HardwareMftEncoderDiscovery` y codec JPEG; `WindowsScreenCaptureService` (GDI), `WindowCaptureService`, `CaptureSourceDiscoveryService` y `WasapiMicrophoneCaptureService`.
- **Pantalla virtual y escritorio seguro en Windows:** backends `ParsecVddBackend` / `VirtualDriversVddBackend`, `VddSettingsXmlHelper`, `VirtualDisplayDriverInstallerService`, `WindowsDisplayTopologyManager` (CCD), `ProcessWatchdogLauncher` + ejecutable `windows-display-watchdog`, y `SecureAgent` + ejecutable `windows-secure-host` (UAC/Winlogon).
- **Linux Wayland y macOS:** PipeWire + XDG Desktop Portal en Linux (captura, audio e input permitido); ScreenCaptureKit, CoreAudio y CGEvent en macOS. `CrossPlatformScreenCaptureService` **no se porta como captura real** (generaba frames sintéticos; toda capacidad sin backend real debe anunciarse como no disponible).
- **UI, interoperabilidad cruzada y empaquetado:** `apps/desktop-flutter` con `flutter_rust_bridge`/FFI, pruebas de interoperabilidad en vivo `.NET ↔ Rust` por canal, benchmarks frente a la línea base y `packaging/{windows,linux,macos}`.

## Verificación

- `cargo test --workspace` (328 pruebas en este corte; las 2 de integración X11
  requieren display y se saltan sin él).
- X11 contra un Xvfb desechable:
  `LSS_X11_TEST_DISPLAY=127.0.0.1:99 cargo test -p screen_sharing_x11`.
- `cargo clippy --workspace --all-targets -- -D warnings`.
- `cargo fmt --all --check`.
- CI: `.github/workflows/rust-ci.yml`.
