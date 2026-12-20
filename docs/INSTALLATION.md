# Instalar AMSpace y conceder sus permisos

[Descarga el instalador DMG más reciente de AMSpace](https://github.com/amartinrojarvis/amspace/releases/latest/download/AMSpace-installer.dmg). La [publicación oficial](https://github.com/amartinrojarvis/amspace/releases/latest) también ofrece el ZIP habitual, checksums y la firma Ed25519 del DMG.

Requisitos: macOS 13 o posterior. Esta versión requiere Apple Silicon. La última para Intel es [AMSpace 1.2.11](https://github.com/amartinrojarvis/amspace/releases/tag/v1.2.11). AMSpace es código abierto con [licencia MIT](../LICENSE).

## Transición opcional

En macOS 27.3 o posterior puedes activar **Ajustes → Atajos → Ocultar el recorrido entre escritorios**. Autoriza AMSpace en **Privacidad y seguridad → Grabación de pantalla y audio del sistema** si quieres ocultar el recorrido. La app solo solicita una imagen temporal de la pantalla de origen por envío manual, sin audio, archivos ni transmisión. Puedes desmarcar la opción y retirar el permiso. Sin él, los traslados siguen siendo visibles.

## Idioma

AMSpace funciona en español e inglés. Sigue el primer idioma compatible de macOS y usa inglés si no hay ninguno. En **Ajustes → General → Idioma** puedes escoger Sistema, Español o English; vuelve a abrir la app para aplicarlo. No cambia el idioma del sistema ni tus distribuciones.

El instalador en desarrollo muestra las instrucciones en ambos idiomas y el alias estándar **Applications**. **Léeme primero.rtf** conserva su nombre y contiene también una sección completa en inglés con instalación, permisos y privacidad.

## Copiar a Aplicaciones

1. Descarga el archivo desde la publicación oficial. No necesitas cuenta ni token de GitHub.
2. Abre el DMG y arrastra **AMSpace** sobre **Aplicaciones**. La ventana muestra los pasos y contiene **Léeme primero.rtf**, que se puede leer sin ejecutar la app. Si ya está abierta, sal de AMSpace antes de sustituirla.
3. Espera a que termine la copia y expulsa el disco.
4. Abre **Aplicaciones/AMSpace.app**, no la copia del DMG ni la de Descargas.
5. AMSpace aparece en la barra de menús, sin icono permanente en el Dock. **Clic derecho en el indicador → Ajustes…**.

Con el ZIP, descomprímelo y mueve `AMSpace.app` a Aplicaciones; los pasos de apertura y permisos son los mismos. Para actualizar una instalación existente, haz clic derecho en el indicador y elige **Buscar actualizaciones…**.

## Si macOS bloquea la primera apertura

**La distribución actual está firmada ad hoc, sin Developer ID ni notarización de Apple.** El DMG no elimina esta limitación ni concede permisos automáticamente. Un checksum comprueba igualdad de bytes, no aprobación de Apple.

Solo si la descarga procede de la publicación oficial y confías en ella:

1. Intenta abrir la copia de Aplicaciones.
2. Abre **Ajustes del Sistema → Privacidad y seguridad**.
3. Usa **Abrir igualmente** para AMSpace y confirma la apertura cuando macOS lo solicite. Los nombres pueden variar según la versión del sistema.

**No continúes ante una advertencia de malware o de que la app dañará tu equipo.** Conserva el aviso y comunícalo al proyecto. No desactives Gatekeeper ni SIP, no elimines la cuarentena y no ejecutes comandos para evitar las comprobaciones del sistema. También puedes revisar y compilar el código localmente siguiendo el [README](../README.md#compilar).

## Conceder Accesibilidad

1. En la guía de AMSpace pulsa **Abrir Accesibilidad…**, o abre **Ajustes del Sistema → Privacidad y seguridad → Accesibilidad**. En algunas versiones el panel puede llamarse «Control de dispositivos y acceso a datos».
2. Activa **AMSpace**. Si no aparece, pulsa **+** y selecciona **Aplicaciones/AMSpace.app**. Autoriza el cambio con contraseña o Touch ID si macOS lo pide.
3. Las funciones que ya estaban habilitadas se reactivan al conceder el permiso, sin mover, abrir o cerrar otra ventana. **Revisar permiso** permite comprobarlo manualmente. Si el sistema solicita reiniciar la app, sal y abre otra vez la copia instalada.
4. Activa Borde, Foco o Mosaico solo cuando lo desees: están desactivados inicialmente. Los nuevos atajos de pestañas se activan expresamente en Ajustes → Atajos.

El indicador de escritorios funciona sin Accesibilidad; gestionar ventanas y cambiar de escritorio con clic requiere el permiso. **Solo la opción «Ocultar el recorrido entre escritorios» pide Grabación de pantalla. No se requiere Monitorización de entrada.** AMSpace no puede concederse Accesibilidad a sí misma.

Tras una actualización ad hoc, macOS puede conservar la autorización para la firma anterior. Si la copia instalada sigue indicando permiso pendiente, sal de AMSpace, retira su entrada antigua de Accesibilidad y añade de nuevo la copia de Aplicaciones. No restablezcas los permisos de otras apps.

## Privacidad y seguridad

- **Accesibilidad es un permiso sensible:** permite consultar y manipular ventanas de otras aplicaciones, incluidos títulos, posición y tamaño. Concédelo solo a software de confianza. Puedes revocarlo desde Ajustes del Sistema.
- **Sin cuenta ni telemetría.** Las preferencias se guardan localmente en `NSUserDefaults`. Las previews usan geometría e iconos, no imágenes del contenido de las ventanas.
- **Conexiones de actualización:** Sparkle consulta el catálogo y descarga paquetes de GitHub. La búsqueda automática está desactivada inicialmente y se controla en Ajustes → General. Estas descargas implican una conexión a los servidores, como cualquier descarga web.
- **Ed25519 verifica el canal de actualización**, pero no sustituye Developer ID ni notarización. La instalación necesita tu intervención.
- **Copiar diagnóstico** coloca información técnica en el portapapeles. Revísala antes de compartirla: puede incluir identificadores de ventanas, procesos, pantallas y preferencias. La app no la publica automáticamente.
- Las licencias de AMSpace y sus componentes se incluyen dentro del bundle, en `Contents/Resources`.

## Ayuda y desinstalación

La guía se vuelve a abrir desde **Ajustes → General → Instalación y ayuda**. Puedes desmarcar **Mostrar ayudas en los primeros usos**; los errores operativos no se silencian. Clic derecho o Control-clic en una pestaña muestra sus acciones. **Pausar Mosaico** conserva la distribución y detiene sus colocaciones; Reanudar está siempre en la barra lateral de Ajustes.

Para desinstalar: desactiva Abrir al iniciar sesión, sal de AMSpace, elimina la app de Aplicaciones y retira su permiso de Accesibilidad. No hace falta modificar permisos o preferencias de otras apps.

## Construir el instalador

```sh
./scripts/bundle.sh
./scripts/dmg.sh
```

El resultado es `dist/AMSpace-installer.dmg`. El empaquetado usa `hdiutil`, Swift/AppKit, `textutil` y Finder, sin dependencias de terceros. **Necesita una sesión gráfica con Finder**; macOS puede solicitar permiso de Automatización al proceso que empaqueta. Ese permiso es de la herramienta de construcción, no un requisito para quien instala AMSpace.

El script trabaja en un volumen temporal, comprueba la firma del bundle y la integridad del DMG, y desmonta/limpia sus recursos. No modifica la app instalada, sus preferencias ni los archivos publicados en `updates/`. Si Finder no puede guardar la disposición, falla en lugar de entregar un instalador incompleto. CI comprueba la sintaxis y los tipos de sus fuentes, pero no simula una instalación interactiva.

Para preparar una publicación con DMG y firma separada, sigue [UPDATES.md](UPDATES.md). Sparkle mantiene el ZIP como paquete de actualización.
