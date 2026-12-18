# Migración Rust

Estado del port de LanScreenShare a un workspace Rust (issue #50, ADR-004).
La solución .NET sigue siendo la referencia de comportamiento y no se retira.

## Estructura actual

```text
Cargo.toml                     workspace virtual (resolver 3, edición 2024)
rust-toolchain.toml            Rust 1.100.1 + rustfmt/clippy
shared_kernel/                 ids tipados, ChannelType, Clock
contexts/
  device_trust/
    domain/                    SAS, permisos, PairedDevice, ActiveSession, tokens
    app/                       SessionAuthority + puertos (store, clock, tokens, observer)
  screen_sharing/
    domain/                    StreamTelemetry + AdaptiveBitrateController
  audio/
    domain/                    AudioVideoSyncController
```

Los adaptadores nativos, `apps/desktop-flutter`, `network_transport` y
`packaging/` se añadirán cuando cada capacidad tenga su fase.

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

## Pendiente (no portado todavía)

- Captura/audio nativos: DXGI, GDI, Media Foundation, WASAPI, PipeWire,
  ScreenCaptureKit, entrada remota, VDD/CCD y SecureHost (adaptadores por
  plataforma).
- `CrossPlatformScreenCaptureService`: **no se porta como captura real**;
  genera frames sintéticos. En Rust una plataforma sin backend debe reportar
  la capacidad como no disponible.
- Almacenes de identidad (`WindowsDpapiIdentityKeyStorage`,
  `CrossPlatformIdentityKeyStorage`, `JsonPairedDeviceStore`) y migración de
  datos existentes.
- Protocolos de red y transporte (`network_transport`) y vectores de
  interoperabilidad por canal.
- UI Flutter y el puente `flutter_rust_bridge`.

## Verificación

- `cargo test --workspace` (57 pruebas en este corte).
- `cargo clippy --workspace --all-targets -- -D warnings`.
- `cargo fmt --all --check`.
- CI: `.github/workflows/rust-ci.yml`.
