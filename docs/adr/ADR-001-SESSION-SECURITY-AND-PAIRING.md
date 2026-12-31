# ADR-001: Arquitectura de Seguridad de Sesión, Autenticación Mutua (mTLS) y Emparejamiento en LanScreenShare

* **Estado:** Propuesto (Revisión Final 5 — Especificación Completa y Aprobación Condicionada Resuelta)
* **Fecha:** 2026-11-04
* **Rama:** `feature/ui-and-architecture-refinement`
* **Módulos afectados:** `LanScreenShare.Core`, `LanScreenShare.Network`, `LanScreenShare.Desktop`
* **Decisores:** Equipo de Arquitectura de LanScreenShare

---

## 1. Contexto y Problema

LanScreenShare opera mediante una topología de red local multi-puerto sobre TCP/UDP:
* **Puerto 5000 (UDP):** Descubrimiento y anuncio de presencia en la subred.
* **Puerto 5001 (TCP):** Transmisión de vídeo (fotogramas H.264 / JPEG con encabezado binario de 32 bytes) y señalización de sesión.
* **Puerto 5002 (TCP):** Transmisión de audio (muestras PCM sin comprimir).
* **Puerto 5003 (TCP):** Control remoto bidireccional (eventos de ratón y teclado inyectados en Windows mediante `SendInput`).

### Vulnerabilidades del Modelo Actual
1. **Canales TCP huérfanos y desvinculados:** Cada puerto escucha de forma independiente. No existe correlación criptográfica entre los sockets. Un cliente puede conectarse a 5003 sin estar conectado a 5001 ni 5002.
2. **Ausencia de autenticación e integridad en el transporte:** El tráfico viaja en texto claro sin cifrado TLS. Cualquier dispositivo en la LAN con un analizador de red puede capturar la pantalla y el micrófono del anfitrión.
3. **Identificación efímera y falsificable:** La identidad del cliente se reduce a la cadena `RemoteEndPoint` (`IP:puerto`). La aprobación visual en UI aprueba una dirección IP, pero no autentica la identidad criptográfica del par.
4. **Falta de exclusividad de control:** Si dos clientes acceden a 5003, ambos pueden emitir `SendInput` simultáneamente, provocando colisiones impredecibles en el escritorio.
5. **Riesgo de entradas atascadas:** La desconexión intempestiva del controlador puede dejar teclas modificadoras o botones de ratón presionados en el sistema operativo del anfitrión.

---

## 2. Modelo de Amenazas y Alcance

### 2.1 Amenazas Contempladas y Mitigadas
| Vector de Amenaza | Descripción | Mitigación en este ADR |
| :--- | :--- | :--- |
| **T1: Suplantación de identidad (Spoofing)** | Un equipo de la LAN finge ser un visor legítimo o suplanta su dirección IP mediante ARP spoofing. | Certificados X.509 por dispositivo con mTLS 1.3 y emparejamiento con *Certificate Pinning* de huella canónica SHA-256. |
| **T2: Interceptación y espionaje (Eavesdropping)** | Un tercero en la misma red Wi-Fi/cableada captura paquetes de vídeo o audio. | Cifrado obligatorio TLS 1.3 con suites modernas (`TLS_AES_256_GCM_SHA384`, `TLS_CHACHA20_POLY1305_SHA256`). |
| **T3: Conexión de control no autorizada** | Un atacante se conecta directamente al puerto 5003 sin pasar por el flujo de vídeo para inyectar entradas. | El puerto 5003 no admite datos sin presentar un `ChannelAttachmentToken` atómico de un solo uso derivado de una sesión mTLS autorizada. |
| **T4: Ataque de repetición (Replay)** | Reenvío de paquetes de control capturados para ejecutar comandos no deseados. | Números de secuencia monotónicos `ulong` por sesión y protección anti-replay inherente de TLS 1.3. |
| **T5: Confusión de sesión multicliente** | Eventos de múltiples visores entremezclados en el control del anfitrión. | Principio de *Single Active Controller* (exclusividad estricta garantizada por bloqueo atómico). |
| **T6: Intermediarios activos (MitM) en primer contacto** | Sustitución de identidad durante el descubrimiento o emparejamiento inicial. | Detección probabilística de intermediarios activos mediante comparación humana fuera de banda de un código SAS de 6 dígitos derivado de la transcripción canónica. |

### 2.2 Amenazas Fuera de Alcance (Out of Scope)
* **Endpoints comprometidos:** Si el visor emparejado contiene malware o un troyano con acceso a su clave privada, este ADR no puede distinguir comandos legítimos del usuario de comandos inyectados por el malware en ese visor.
* **Acceso físico al anfitrión:** Si un atacante tiene acceso físico al teclado y pantalla del anfitrión, puede aprobar solicitudes o manipular la configuración local.
* **Ataques a nivel de kernel:** Restricciones de UIPI o anti-cheats a nivel de Ring 0 en Windows exceden las capacidades del protocolo de red de LanScreenShare.

---

## 3. Decisión Arquitectónica: Estándares y Autoridad Central

1. **Transporte Seguro Estándar (TLS 1.3 mTLS):**
   * Se rechaza expresamente diseñar criptografía propietaria o protocolos HMAC por paquete caseros.
   * Todos los puertos TCP (5001, 5002, 5003) negocian obligatoriamente **TLS 1.3 mediante `System.Net.Security.SslStream`**.
   * **Sin Fallback:** Si un cliente intenta conectarse sin ClientHello TLS 1.3, el servidor rechaza y cierra el socket inmediatamente.
2. **Autoridad Central de Sesión (`SessionAuthority`):**
   * Reside en `LanScreenShare.Core`. Es la única entidad facultada para crear, asociar y revocar sesiones.
   * Los servidores TCP no toman decisiones de autorización aisladas; delegan estrictamente en `SessionAuthority`.

---

## 4. Identidad Criptográfica, Ciclo de Vida y Recuperación Segura

### 4.1 Abstracción de Almacenamiento de Claves
Para no acoplar `LanScreenShare.Core` a Windows ni a DPAPI, se define una abstracción:
```csharp
namespace LanScreenShare.Core.Security
{
    public interface IIdentityKeyStorage
    {
        Task<X509Certificate2> GetOrCreateIdentityCertificateAsync();
        Task ResetIdentityAsync();
    }
}
```
* **Implementación Windows (`WindowsDpapiIdentityKeyStorage`):**
  * Almacena el certificado en `%LocalAppData%\LanScreenShare\security\identity.pfx`.
  * La clave privada se protege mediante **DPAPI** de Windows con `DataProtectionScope.CurrentUser`.
* **Generación:** Al primer arranque, se genera un par de claves asimétricas **ECDSA (curva secp256r1 / NIST P-256)** con certificado autofirmado X.509v3, vigencia de 2 años, y extensiones EKU `ClientAuth` (`1.3.6.1.5.5.7.3.2`) + `ServerAuth` (`1.3.6.1.5.5.7.3.1`).
* **Política de Falla Segura ante Corrupción (Sin Regeneración Silenciosa):**
  * Si el perfil de Windows se corrompe o cambia de usuario provocando `CryptographicException` al leer el PFX:
    * **La aplicación NO regenera silenciosamente la identidad.**
    * Se bloquea el inicio del servicio y se notifica en UI:
      > *"Fallo de Integridad Criptográfica: La clave privada del dispositivo no pudo descifrarse con el perfil actual de Windows.*
      > *[Reintentar] [Restablecer Identidad (Se invalidarán todos los emparejamientos previos)]"*
    * Solo mediante la confirmación explícita del usuario se genera una clave nueva y se purgan los registros antiguos.

---

## 5. El Emparejamiento Inicial frente a mTLS: Las Dos Fases de Conexión

Para resolver la aparente contradicción entre la validación estricta de mTLS y la necesidad de conectar un dispositivo aún no emparejado:

### 5.1 Fase A: Modo de Emparejamiento Provisional (`ProvisionalPairing`)
1. **Inicio por el anfitrión:** El visor se conecta al puerto 5001 sin saber si el anfitrión ya confía en él. Si no confía, el anfitrión abre el emparejamiento con el mensaje `PROVISIONAL_PAIRING` en lugar de `SESSION_OK`. En las sesiones de proyección, la invitación (`PROJECTION_CLAIM`) se valida antes de emparejar.
2. **mTLS Mutuo Obligatorio:**
   * Ambos extremos (anfitrión y visor) deben presentar sus respectivos certificados X.509 y completar el intercambio TLS 1.3 `CertificateVerify` que demuestra criptográficamente la posesión de las claves privadas.
   * `RemoteCertificateValidationCallback` valida vigencia de fechas, extensiones EKU y longitud de clave del certificado presentado, pero **no exige que la huella esté en `IPairedDeviceStore`**.
3. **Restricción Absoluta de Capacidades:**
   * La sesión se crea con estado `SessionState.ProvisionalPairing`.
   * **Cero streaming de vídeo, cero audio, cero control remoto.**
   * Los únicos mensajes procesados son `PROVISIONAL_PAIRING` (con las etapas del punto 4) y `ERROR`.
4. **Intercambio de Nonces con Compromiso Previo (*hash commitment*):**

   | Paso | Sentido | `PairingStage` | Contenido |
   | :--- | :--- | :--- | :--- |
   | 1 | Anfitrión → visor | `COMMIT` | `PairingCommitment`: compromiso con $N_{\text{Host}}$ |
   | 2 | Visor → anfitrión | `NONCE` | `PairingNonce`: $N_{\text{Viewer}}$ |
   | 3 | Anfitrión → visor | `REVEAL` | `PairingNonce`: $N_{\text{Host}}$; el visor lo contrasta con el compromiso |
   | 4 | — | — | Cada extremo calcula el SAS (sección 6) y ambos usuarios lo comparan |
   | 5 | Visor → anfitrión | `CONFIRM` o `ABORT` | Decisión del usuario del visor, sin el código |
   | 6 | Anfitrión → visor | — | `SESSION_OK` si su usuario aprobó y recibió `CONFIRM`; `ERROR` en otro caso |

   $$\text{Commitment} = \text{SHA256}(\text{"LanScreenShare-Commit-v1"} \parallel \text{uint32}(1) \parallel \text{SHA256}(C_{\text{Host}}) \parallel \text{SHA256}(C_{\text{Viewer}}) \parallel N_{\text{Host}})$$

   * Los nonces y el compromiso viajan en hexadecimal dentro de la trama JSON de la sección 11.
   * **Por qué hace falta:** con solo 20 bits de SAS, quien conozca ambos nonces antes de enviar el suyo puede probar valores hasta que los códigos de los dos extremos coincidan. El compromiso obliga a fijar $N_{\text{Host}}$ antes de ver $N_{\text{Viewer}}$, de modo que un intermediario solo dispone de un intento a ciegas.
   * El anfitrión no registra al visor hasta tener su propia aprobación **y** el `CONFIRM`. El visor no acepta `SESSION_OK` de un anfitrión cuya huella no haya verificado.
   * El visor guarda los anfitriones verificados aparte de los dispositivos autorizados a conectarse a él: verificar un anfitrión no le concede ningún acceso.
   * **Compatibilidad:** los visores anteriores rechazan `COMMIT` y muestran su `ErrorMessage`, que pide actualizar. Los dispositivos ya emparejados no cambian.
5. **Protección contra DoS y Ataques de Fuerza Bruta en Emparejamiento:**
   * **Cola de solicitudes pendientes:** Se admiten hasta 3 solicitudes de emparejamiento provisional simultáneas en cola de espera.
   * **Timeout de Inactividad:** 30 segundos por solicitud; si el cliente no responde, el socket se libera.
   * **Rate Limiting Acumulativo y Enfriamiento (Backoff):** Máximo 3 intentos de emparejamiento fallidos consecutivos en un periodo de 15 minutos por subred / dispositivo. Tras el tercer fallo, la dirección entra en un periodo de bloqueo temporal de 10 minutos.
   * **Cancelación en UI:** El anfitrión dispone de un botón `[Cancelar Solicitud]` en la tarjeta de emparejamiento para descartar inmediatamente la solicitud.

### 5.2 Fase B: Modo de Sesión Normal (Dispositivos Emparejados)
* En conexiones ordinarias, `RemoteCertificateValidationCallback` aplica **Certificate Pinning estricto**:
  * Si la huella SHA-256 del certificado del visor no existe en `IPairedDeviceStore` o está en la lista de revocados, el callback retorna `false` y el handshake TLS se interrumpe inmediatamente a nivel de transporte.

---

## 6. Especificación Formal del Protocolo SAS de Comparación de Identidades

### 6.1 Fundamento y Matización de Garantías Criptográficas
* **Naturaleza del Mecanismo:** Se trata de un **protocolo de comparación de identidades criptográficas con verificación humana fuera de banda**.
* **Diferenciación con ZRTP (RFC 6189):** La analogía con ZRTP se limita estrictamente a la finalidad de presentar un código corto para validación verbal entre usuarios. Técnicamente son distintos: ZRTP deriva su SAS de un secreto compartido Diffie-Hellman mediante hash commitment; LanScreenShare utiliza una transcripción canónica de identidades públicas X.509 y nonces generados en una sesión mTLS 1.3.
* **Nivel de Garantía (Probabilístico, no absoluto):**
  Un código SAS de 6 dígitos decimales posee un espacio de búsqueda de $1\,000\,000$ posibilidades ($\approx 20$ bits de entropía efectiva). La probabilidad de que un intermediario activo logre colisionar aleatoriamente el código en un intento independiente es:
  $$P(\text{acierto}) \approx \frac{1}{1\,000\,000} = 10^{-6}$$
  No constituye una garantía matemática absoluta. La seguridad del sistema radica en la combinación de esta improbabilidad con los **límites acumulativos de intentos fallidos (máximo 3 intentos antes de bloqueo temporal de 10 minutos)** y la inspección humana diligente.

### 6.2 Especificación Canónica de la Transcripción
Para evitar cualquier ambigüedad de serialización o problemas de interoperabilidad, todos los campos de longitud variable están delimitados con prefijos de longitud explícitos en formato Big-Endian:

$$\text{CanonicalTranscript} = \text{DomainTag} \parallel \text{ProtocolVersion} \parallel \text{HostRole} \parallel \text{HostCertLen} \parallel \text{DER}(C_{\text{Host}}) \parallel \text{ViewerRole} \parallel \text{ViewerCertLen} \parallel \text{DER}(C_{\text{Viewer}}) \parallel N_{\text{Host}} \parallel N_{\text{Viewer}}$$

#### Detalle de Campos y Codificación
1. **DomainTag:** Cadena UTF-8 fija de 25 bytes: `"LanScreenShare-Pairing-v1"`.
2. **ProtocolVersion:** Entero de 4 bytes en Big-Endian: `uint32(1)`.
3. **HostRole:** Byte literal: `0x01` (`'H'`).
4. **HostCertLen:** Entero de 4 bytes en Big-Endian con la longitud en bytes del certificado del anfitrión.
5. **DER($C_{\text{Host}}$):** Bytes crudos en codificación DER del certificado X.509 del anfitrión.
6. **ViewerRole:** Byte literal: `0x02` (`'V'`).
7. **ViewerCertLen:** Entero de 4 bytes en Big-Endian con la longitud en bytes del certificado del visor.
8. **DER($C_{\text{Viewer}}$):** Bytes crudos en codificación DER del certificado X.509 del visor.
9. **$N_{\text{Host}}$:** Nonce criptográfico de 16 bytes fijos generado por el anfitrión vía `RandomNumberGenerator`.
10. **$N_{\text{Viewer}}$:** Nonce criptográfico de 16 bytes fijos generado por el visor vía `RandomNumberGenerator`.

### 6.3 Derivación Determinista del SAS de 6 Dígitos
1. **Hash Canónico:**
   $$\text{Hash} = \text{SHA256}(\text{CanonicalTranscript})$$
2. **Extracción y Formato:**
   * Se toman los primeros 4 bytes de $\text{Hash}$ como entero de 32 bits sin signo en Big-Endian, enmascarando el bit de signo:
     ```csharp
     uint rawVal = BinaryPrimitives.ReadUInt32BigEndian(hash.AsSpan(0, 4)) & 0x7FFFFFFF;
     uint sasCode = rawVal % 1_000_000;
     string sasFormatted = $"{sasCode / 1000:D3}-{sasCode % 1000:D3}"; // Formato: XXX-XXX
     ```

### 6.4 Comparación Fuera de Banda Obligatoria
* Los usuarios deben comparar el código de 6 dígitos visualmente o verbalmente a través de un **canal fuera de banda e independiente del canal provisional** (ej. presencia física en la sala, llamada telefónica o mensaje seguro externo).
* **Queda estrictamente prohibida la transmisión o validación automática del código SAS a través del propio canal TCP de la aplicación**.
* El anfitrión solo registra la huella en `IPairedDeviceStore` tras pulsar manualmente el botón `[Confirmar Código Coincidente]`.

---

## 7. Validación Rigurosa de Certificados

La función `ValidateRemoteCertificate` valida en cada conexión:
1. `SslStream.SslProtocol == SslProtocols.Tls13`.
2. Vigencia: `NotBefore <= DateTime.UtcNow <= NotAfter`.
3. Extensiones EKU: debe contener `ClientAuth` (`1.3.6.1.5.5.7.3.2`) en el visor o `ServerAuth` (`1.3.6.1.5.5.7.3.1`) en el anfitrión.
4. Longitud de clave: Mínimo ECDSA P-256 o RSA 2048 bits.
5. Huella SHA-256: contrastada contra `IPairedDeviceStore`.

---

## 8. Consumo Atómico y Seguro de `ChannelAttachmentToken`

Para evitar que una solicitud maliciosa o malformada invalide un token legítimo:

```mermaid
flowchart TD
    A["Cliente envía CHANNEL_ATTACH (TokenId, SessionId, Channel)"] --> B{"¿Sesión existe y está activa?"}
    B -- No --> C["Retornar 404 (SessionNotFound) y cerrar socket"]
    B -- Sí --> D{"¿Token existe en memoria?"}
    D -- No --> E["Retornar 404 (TokenNotFound) y cerrar socket"]
    D -- Sí --> F{"¿Token coincide con SessionId y PeerFingerprint?"}
    F -- No --> G["Retornar 401 (Unauthorized) y cerrar socket"]
    F -- Sí --> H{"¿Token coincide con AllowedChannel?"}
    H -- No --> I["Retornar 400 (ChannelMismatch). NO CONSUMIR TOKEN."]
    H -- Sí --> J{"¿Token expiró (DateTime.UtcNow > ExpiresAt)?"}
    J -- Sí --> K["Consumir token y retornar 410 (TokenExpired)."]
    J -- No --> L["Consumo atómico: _tokens.TryRemove(TokenId). Registrar canal en sesión. Retornar 200."]
```

* **Preservación ante error de canal:** Si un token expedido para Audio se presenta por error en el puerto 5003, **no se destruye**. Se rechaza la solicitud pero el token permanece disponible para su canal legítimo hasta que expire.
* **Invalidación en cascada:** Al cerrar la sesión primaria 5001, todos los tokens asociados a su `SessionId` se purgan inmediatamente.

---

## 9. `InjectedInputTracker`: Coherencia, Serialización y Resultados Parciales

1. **Gestión de Resultados Parciales de `SendInput`:**
   * En Windows, `SendInput` devuelve la cantidad de eventos efectivamente inyectados:
     ```csharp
     uint inserted = SendInput((uint)events.Length, events, Marshal.SizeOf<INPUT>());
     ```
   * Solo los primeros `inserted` eventos se incorporan al conjunto de teclas/botones activos en el tracker.
2. **Serialización Estricta:**
   * Las operaciones de inyección y el estado del tracker están protegidos por un `lock (_inputLock)` para prevenir condiciones de carrera entre hilos de lectura y cancelación.
3. **Liberación Idempotente Exclusiva:**
   * Ante desconexión o revocación, el tracker emite `KEYUP` / `MOUSEBUTTONUP` **únicamente sobre las teclas registradas que LanScreenShare insertó**.
   * Se prohíbe terminantemente la emisión ciega de modificadores universales. El teclado físico del anfitrión no es interferido.

---

## 10. Protocolo LSI2 y Compatibilidad

* **Formato del Encabezado LSI2 (28 bytes):**
  * `Magic` (4 bytes): `0x4C534932` ("LSI2").
  * `SequenceNumber` (8 bytes, `ulong` monotónico).
  * `Timestamp` (8 bytes, `ulong` monotónico via `Stopwatch.GetTimestamp()`).
  * `Payload` (8 bytes): EventType (1), Button (1), WheelDelta (2), KeyCode (4).
* **Rechazo de Versiones Anteriores (Sin Fallback):**
  * Si un cliente intenta conectarse con el magic anterior `LSI1` (20 bytes), el anfitrión responde con error de protocolo `400 BadProtocolVersion` y desconecta el socket.

---

## 11. Límites de Recursos y Protección Anti-DoS

| Recurso | Límite Estricto | Acción ante Exceso |
| :--- | :--- | :--- |
| **Señalización JSON (5001)** | Máximo **16 KB** | Cierre inmediato del socket. |
| **Paquete de Control (5003)** | Exactamente **28 bytes** | Descarte y desconexión si el magic no coincide. |
| **Timeout de Handshake mTLS** | **10 segundos** | Destrucción del socket. |
| **Timeout de Emparejamiento Provisional** | **30 segundos** por solicitud | Cancelación y cierre de socket. |
| **Timeout de Token de Asociación** | **15 segundos** | Rechazo con código `410`. |
| **Límite de Anuncios UDP 5000** | Máx. 1 paquete / seg por host | Visor ignora ráfagas > 5 paquetes / seg por IP. |
| **Rendimiento TLS 1.3** | *Pendiente de benchmark empírico* | Se medirá formalmente en la Fase de Rendimiento. |

---

## 12. Decisiones Cerradas, Abiertas y Riesgos Residuales

### Decisiones Cerradas
* mTLS 1.3 con `SslStream` sin protocolos criptográficos caseros.
* Emparejamiento SAS de 6 dígitos mediante comparación canónica delimitada por longitudes con `SHA256`.
* Separación formal entre *Emparejamiento Provisional* (sin capacidades de datos) y *Sesión Normal* (mTLS Pinning).
* Token de canal con validación de tipo previa al consumo.
* `InjectedInputTracker` con gestión de resultados parciales de `SendInput`.
* Rechazo estricto de clientes LSI1.

### Decisiones Abiertas (Futuras)
* Implementación de Acceso Desatendido por PIN (PAKE).
* Almacén de claves nativo para Linux (`libsecret`) y macOS (`Keychain`).
* Pruebas de interoperabilidad con vectores de prueba comunes para la serialización de la transcripción en futuras plataformas.

### Riesgos Residuales
* **Visor .NET sin fijación del anfitrión:** el visor de escritorio .NET verifica el código cuando el anfitrión lo pide, pero todavía acepta `SESSION_OK` de un anfitrión que nunca verificó. El visor Rust/Flutter lo rechaza.
* **Límite de resolución humana:** Un código de 6 dígitos ofrece protección probabilística ($10^{-6}$ por intento); su seguridad descansa en la verificación atenta del usuario y en el bloqueo temporal por rate limiting tras 3 fallos consecutivos.
* **Pérdida de clave DPAPI:** Si el anfitrión corrompe su perfil de Windows, requerirá restablecer manualmente su identidad, exigiendo un nuevo emparejamiento con sus visores.
