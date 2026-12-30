# Declaración de Accesibilidad (`ACCESSIBILITY.md`)

En **LanScreenShare** nos esforzamos por que la aplicación de escritorio y el cliente móvil sean accesibles y utilizables para el mayor número posible de personas, incluyendo usuarios que dependen de navegación por teclado, alto contraste o tecnologías de asistencia.

## Compromiso y objetivos

Buscamos alinear los controles propios de la interfaz de usuario (menús, diálogos de emparejamiento SAS, selección de fuentes, dispositivos confiables, transferencia de archivos y ajustes) con las pautas **WCAG 2.1 Nivel AA** en lo aplicable a aplicaciones nativas de escritorio y móviles:

- Navegación completa por teclado y orden de foco predecible en escritorio.
- Etiquetas descriptivas y semántica clara para controles interactivos (botones, conmutadores, selectores de monitor/ventana y estados de conexión).
- Contraste legible entre texto y fondo, y diseño adaptativo (`NavigationBar` / `NavigationRail`) que respeta escalado de pantalla y texto del sistema.
- Indicadores de estado que no dependen únicamente del color (uso combinado de texto, iconos y etiquetas de estado).

## Entornos y tecnologías de asistencia objetivo

- **Escritorio (Windows, Linux y macOS)**:
  - Navegación por teclado y atajos del sistema.
  - Lectores de pantalla compatibles con los árboles de accesibilidad nativos de **Avalonia UI** y **Flutter** (por ejemplo, Windows Narrator, NVDA, Orca y VoiceOver en macOS).
- **Móvil (Android e iOS — cliente Flutter adaptativo)**:
  - TalkBack (Android) y VoiceOver (iOS) en las vistas de navegación, emparejamiento y configuración.
  - Áreas táctiles con tamaño mínimo cómodo para interacción en teléfonos y tabletas.

## Limitaciones conocidas

- **Lienzo de vídeo remoto en tiempo real**: el área donde se proyecta la pantalla remota muestra un flujo de vídeo (píxeles H.264 / JPEG) y no expone el árbol semántico de la interfaz del equipo remoto a los lectores de pantalla locales.
- **Modo Videojuegos 3D / captura de ratón relativo**: cuando el modo de entrada relativa está activo, el puntero queda capturado en el visor hasta que el usuario libera el foco mediante la combinación de salida configurada.
- **Servicio de Accesibilidad en Android (`RemoteControlAccessibilityService`)**: en Android, cuando el dispositivo actúa como emisor con control remoto habilitado, la API `AccessibilityService` se utiliza estrictamente con consentimiento explícito del usuario para inyectar gestos táctiles remotos. Su activación es opcional y puede revocarse en cualquier momento desde los ajustes del sistema.

## Cómo reportar barreras de accesibilidad

Si encuentras algún problema de accesibilidad, falta de etiquetas, foco bloqueado por teclado o contraste insuficiente:

1. Abre un reporte en GitHub Issues: <https://github.com/ginobermudez76/LanScreenShare/issues/new/choose>
2. Indica:
   - Plataforma y versión del sistema operativo (Windows, Linux, macOS, Android o iOS).
   - Tecnología de asistencia utilizada (si aplica) y versión.
   - Vista o flujo afectado y pasos para reproducirlo.

Agradecemos cualquier reporte o contribución que nos ayude a mejorar la accesibilidad del proyecto.
