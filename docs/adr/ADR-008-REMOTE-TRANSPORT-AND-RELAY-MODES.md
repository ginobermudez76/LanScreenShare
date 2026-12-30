# ADR-008: Modos de Transporte Remoto, NAT Traversal (ICE/STUN/TURN) y Servidor Privado de Retransmisión

- **Estado:** Propuesto / Aceptado como guía arquitectónica
- **Fecha:** 2026-12-30
- **Relacionado con:** `ADR-001` (mTLS + SAS), `ADR-004` (Migración Rust + Flutter), `ADR-005` (Tokio + Rustls), `ADR-006` (`AGPL-3.0-only`), `ADR-007` (Móvil Android/iOS)

---

## 1. Contexto y Motivación

El núcleo principal de **LanScreenShare** está diseñado para operar al 100% en redes locales (**LAN Mode**) sin depender de Internet, cuentas de usuario ni servidores externos.

Sin embargo, existen dos escenarios adicionales que el protocolo LAN directo no cubre por sí solo:

1. **Acceso a distancia a través de Internet (Perfil A — *Internet Cloud Mode*):** emparejar y transmitir entre dispositivos detrás de NATs domésticos o redes móviles/Wi-Fi distintas, priorizando conexión P2P directa mediante **ICE/STUN** y recurriendo a **TURN/Relay** únicamente cuando el NAT simétrico o el firewall impidan el enlace directo.
2. **Redes privadas, corporativas, universitarias o aisladas (Perfil B — *Private Self-Hosted Relay Mode*):** entornos con múltiples VLANs, VPNs o redes *air-gapped* donde el broadcast UDP (`5000`) no cruza subredes y el usuario desea instalar y controlar su propio servidor de señalización y retransmisión sin ninguna salida a Internet ni dependencias en la nube.

El objetivo de este ADR es habilitar ambos escenarios como **complementos estrictamente opcionales y aislados**, preservando intacta la garantía *offline-first* de **LAN Mode**.

---

## 2. Decisión Arquitectónica

Se establece una separación explícita en **tres modos de transporte mutuamente excluyentes** representados por un enumerado de dominio `NetworkTransportMode` con política ***fail-closed***:

| Modo | Salida a Internet | Señalización / Relay | Garantía de aislamiento |
| :--- | :---: | :--- | :--- |
| **`LanOnly`** *(por defecto)* | **Prohibida** | Ninguna (UDP `5000` + IP manual + TCP `5001–5005`) | Cero consultas DNS externas, cero conexiones a STUN/TURN o servidores de señalización. |
| **`PrivateRelay` (Perfil B)** | **Prohibida** | Servidor propio `apps/relay-server` configurado por el usuario (`wss://` + pin TLS/CA privado) | Bloquea cualquier STUN/TURN público o endpoint fuera de la configuración privada. |
| **`InternetCloud` (Perfil A)** | **Explícita (opt-in)** | Infraestructura de señalización remota + **ICE/STUN** (P2P primero) + **TURN** (fallback) | Requiere activación consciente por el usuario y mantiene cifrado E2EE extremo a extremo. |

### 2.1 Separación modular en el workspace Rust

Para no contaminar los crates de dominio ni el transporte LAN actual (`network_transport`):

- **`crates/remote_transport`** *(nuevo crate opcional)*:
  - Define el puerto de transporte abstracto (`NetworkTransportMode`, `RemoteSessionTransport`) y la política *fail-closed* que impide fugas de tráfico entre modos.
  - Implementa el cliente de señalización (`WSS` sobre TLS 1.3), la negociación **ICE/STUN** (P2P directo) y el fallback **TURN / Relay** para los Perfiles A y B.
  - Reutiliza íntegramente el protocolo binario existente (`LSS1`/`LSS2`, `LSA1`, `LSFT`, `LSST`, control remoto y tokens efímeros `LSAT`) encapsulado dentro del túnel seguro.
- **`apps/relay-server`** *(nuevo binario independiente `lanscreenshare-relay`)*:
  - Servicio ligero en Rust desplegable por el usuario (binario nativo Windows/Linux/macOS, servicio `systemd`/Windows Service o contenedor Docker).
  - Provee señalización autenticada y retransmisión cifrada (TURN/Relay) para redes privadas o aisladas (Perfil B) y también puede alojarse en un VPS propio para uso remoto (Perfil A).
  - No requiere base de datos externa ni cuentas obligatorias; soporta tokens de acceso compartidos o listas de huellas ECDSA P-256 autorizadas.

### 2.2 Seguridad: Cifrado Extremo a Extremo (*Zero-Knowledge Relay*)

Tanto en el Perfil A (`InternetCloud`) como en el Perfil B (`PrivateRelay`):

1. **El servidor de señalización y el servidor TURN/Relay nunca son confiables para ver el contenido:** la sesión interna mantiene autenticación mutua **mTLS / DTLS con certificados ECDSA P-256** y verificación **SAS de 6 dígitos** (`ADR-001`) directamente entre Emisor y Visor.
2. **Emparejamiento remoto efímero:** las invitaciones remotas usan códigos/tokens de un solo uso con caducidad corta (TTL <= 5 minutos) vinculados a la huella criptográfica del dispositivo; la confianza persistente sigue residiendo únicamente en el almacén local cifrado de cada equipo (`DPAPI`, `Secret Service`, `Keychain`).
3. **Protección de red y abuso:** el servidor `apps/relay-server` aplica límites de tasa (*rate limiting*), cuotas de sesiones concurrentes, tiempo máximo de asignación y autenticación obligatoria para evitar su uso como *open relay*.

### 2.3 Cumplimiento de Licencias (`AGPL-3.0-only`)

- Todo el código de `crates/remote_transport` y `apps/relay-server` se licencia bajo **`AGPL-3.0-only`** (`ADR-006`).
- En virtud de la sección §13 de `AGPL-3.0-only`, cualquier tercero que modifique `apps/relay-server` y lo opere como servicio accesible por red debe poner a disposición de los usuarios el Código Fuente Correspondiente.
- Las dependencias externas elegidas (p. ej. `rustls`, `tokio-tungstenite`, `str0m` / `webrtc-ice` / `quinn`) deben ser exclusivamente licencias permisivas (`MIT`, `Apache-2.0`, `BSD`, `ISC`).

---

## 3. Consecuencias

### Positivas
- **LAN Mode permanece intacto:** cero sobrecarga, cero dependencia de Internet y cero telemetría externa por defecto.
- **Soberanía total para usuarios y organizaciones:** el Perfil B (`PrivateRelay`) permite operar en redes corporativas/campus multi-VLAN o completamente aisladas con un único binario ligero.
- **Máxima compatibilidad en Internet:** el Perfil A prioriza P2P directo vía ICE/STUN (mínima latencia y costo de ancho de banda) con fallback confiable a TURN.
- **Reutilización completa:** no se duplican codecs, protocolos de vídeo/audio/archivos ni lógica de confianza (`ADR-001`).

### Compromisos y riesgos a vigilar
- Mayor complejidad operativa en pruebas E2E (requiere simular NAT simétrico y escenarios de fallback TURN en CI).
- Necesidad de mantener indicadores visuales claros en la UI (insignia visible diferenciando `LAN Directo`, `Relay Privado` e `Internet P2P / TURN`).
