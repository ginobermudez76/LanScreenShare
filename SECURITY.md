# Política de Seguridad (`SECURITY.md`)

La seguridad es una prioridad fundamental en **LanScreenShare** debido a su naturaleza de transmisión de pantalla, control remoto, transferencia de archivos, autenticación mutua (`mTLS`) y soporte de escritorio seguro (`SecureHost`).

## Versiones soportadas

Actualmente reciben correcciones de seguridad las siguientes ramas/versiones:

| Versión / Rama | Soportada |
| :--- | :---: |
| `main` (desarrollo activo — .NET 9 + núcleo Rust + Flutter) | ✅ |
| Ramas o versiones anteriores sin soporte activo | ❌ |

## Cómo reportar una vulnerabilidad

**No publiques vulnerabilidades de seguridad en issues públicos ni en Pull Requests abiertos.**

Si descubres un fallo de seguridad, repórtalo de forma privada utilizando **GitHub Security Advisories**:

1. Abre un reporte privado en: <https://github.com/ginobermudez76/LanScreenShare/security/advisories/new>
2. Incluye la mayor cantidad de detalles posible:
   - Componente afectado (por ejemplo: protocolo `mTLS`/SAS, tokens `LSAT`, almacén de credenciales DPAPI/Keychain/Secret Service, Named Pipes de `SecureHost`, transferencia de archivos `LSFT`, FFI Rust/Flutter).
   - Pasos reproducibles o prueba de concepto (PoC).
   - Impacto estimado y configuración del entorno (SO, arquitectura, versión).

### Tiempos estimados de respuesta

- **Acuse de recibo:** en un máximo de **72 horas**.
- **Evaluación inicial y severidad:** en un plazo aproximado de **7 días**.
- **Corrección y divulgación coordinada:** una vez disponible el parche en `main`, se publicará el aviso de seguridad dando crédito al investigador (si así lo desea).

## Alcance de seguridad

Áreas consideradas dentro del alcance prioritario:

- Evasión de autenticación mutua (`mTLS`), verificación de huellas/certificados ECDSA P-256 o emparejamiento SAS.
- Reutilización o secuestro de tokens de adjunción de canal (`LSAT`).
- Escalada de privilegios o fallos de ACL en `LanScreenShare.SecureHost` / `windows-secure-host` y comunicación IPC por Named Pipes.
- Path traversal o escritura arbitraria en el canal de transferencia de archivos (`LSFT`).
- Exposición de claves privadas en almacenamiento local (DPAPI, Secret Service, Keychain, `.pfx.aes`/`.pfx.enc`).
- Problemas de seguridad en memoria o FFI entre Rust (`ffi_bridge`) y clientes nativos/Flutter.
