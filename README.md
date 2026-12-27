<p align="center"><img src="assets/icon.png" width="128" alt="Icono de AMSpace"></p>
<h1 align="center">amspace</h1>
<p align="center">Tu espacio. Tu foco.<br>Un compañero discreto para la barra de menús de macOS, escrito en Rust.</p>
<p align="center"><a href="README.md">Español</a> · <a href="README.en.md">English</a></p>

AMSpace muestra dónde estás con un vistazo: números, puntos o iconos por escritorio. El activo destaca y los demás aparecen atenuados. Haz clic izquierdo en un número, punto o icono para cambiar a ese escritorio. Haz clic derecho o Control-clic para abrir el menú de acciones.

## Idioma

La interfaz funciona en **español e inglés**. Sigue el orden de idiomas preferidos de macOS; si ninguno es compatible, usa inglés. Puedes elegir **Ajustes → General → Idioma → Sistema / Español / English**. **Vuelve a abrir AMSpace** para aplicar el cambio, incluidos los diálogos nativos de actualización.

Solo cambia el idioma de AMSpace: no modifica macOS, los atajos ni las distribuciones guardadas. Los títulos de ventanas, nombres de aplicaciones y plantillas personales conservan su texto original.

## Ajustes

El panel abre por primera vez en **General**. La barra lateral reúne cinco secciones. En **Barra de menús** puedes personalizar el indicador. **Ventanas** muestra cómo queda el borde al cambiar el color y el grosor. **Mosaico** agrupa escenas, plantillas, gestos, pestañas y excepciones. En **Atajos** puedes revisar las combinaciones de teclado.

Usa **Ir a…** para saltar a cualquiera de los 18 destinos. Por ejemplo, **Ir a… → Colocación y gestos** abre Mosaico y desplaza la página hasta sus interruptores. Cuando vuelvas a abrir el panel en otra pantalla, se ajustará al espacio disponible y conservará la sección seleccionada.

### Organización inteligente y privacidad

En **Ajustes → Mosaico → Organización inteligente** puedes activar las sugerencias. Están desactivadas por defecto. Una ★ identifica una opción. Tú decides si la aplicas. No se mueve ninguna ventana automáticamente ni se cambia el foco.

- **Solo geometría** compara las ocho plantillas de la primera página para el escritorio y la pantalla actuales, con entre 2 y 12 huecos. Busca mejorar el espacio útil de la ventana más ajustada y penaliza los cambios de posición o tamaño. Puedes previsualizar la sugerencia como cualquier plantilla. Este modo no consulta ni registra hábitos.
- **Aprendizaje local** cuenta las elecciones de plantillas integradas por combinación de apps y orientación de pantalla. Si ya hay pestañas agrupadas, falta una identidad o hay una app excluida, la plantilla solo se evalúa por geometría. Cuenta también las parejas de apps que apilas mediante el arrastre de ventanas dentro del escritorio o **Apilar con…**. Destaca una preferencia a partir de dos elecciones, sin empates. Con varios destinos de la misma app no escoge uno al azar.
- **Consultar patrones** muestra hasta 64 registros por orden de uso reciente, con identificadores de apps, orientación y plantilla o pareja de apilado y un contador por patrón (máximo 255). Los patrones pueden revelar qué apps usas juntas. Se guardan en las preferencias locales de macOS sin cifrado adicional y pueden aparecer en copias de seguridad. Este motor no registra títulos, contenido, capturas, horas de uso ni pulsaciones, y no envía datos ni necesita un modelo de IA.
- **Excluir app** elimina sus patrones y conserva su identificador para impedir que vuelva a aprenderlos. Puedes quitar la exclusión desde el menú contiguo. **Desactivar** conserva los patrones. **Borrar patrones** limpia los contadores locales y mantiene el modo y las exclusiones. Para empezar de cero sin seguir aprendiendo, desactiva y borra. Las copias anteriores quedan fuera del alcance de AMSpace.

## Contexto

Proyecto personal desarrollado por **Alberto Martín** para su propio uso, utilizando **Astra** y **Qwen 3.8 Flash Next**. La aplicación dispone de interfaz en español e inglés. La optimización y el mínimo consumo de recursos son una prioridad máxima: está pensada para mi portátil y mi estación de escritorio con dos monitores, uno apaisado y otro vertical. Esa configuración guía el diseño, pero no implica compatibilidad o rendimiento máximos universales. [VALIDATION.md](docs/VALIDATION.md) recoge las mediciones, los escenarios realmente comprobados y sus límites.

- Instagram: [@amartinro](https://www.instagram.com/amartinro/)
- X: [@amartinro](https://x.com/amartinro)
- GitHub: [amartinrojarvis](https://github.com/amartinrojarvis)
- Otras webs del autor: [tufotoyvideopromocional.es](https://tufotoyvideopromocional.es/) · [iaparafilmmakers.es](https://www.iaparafilmmakers.es/) · [vilens.es](https://vilens.es/)
- Contacto: [a.martinro@gmail.com](mailto:a.martinro@gmail.com)

## Funciones

- **Escritorio actual.** Tres modos: Puntos, Números e Iconos. 30 iconos nativos (trabajo, código, vídeo, fotografía, comunicaciones, audio, tareas, etc.) y la opción de mantener un número en cada escritorio. El activo destaca en blanco en modo oscuro; el color se adapta al aspecto del sistema. A partir de diez escritorios se compacta a `3 / 12`.
- **Menú de la barra.** El clic izquierdo selecciona ese escritorio. Con más de nueve escritorios, el indicador compacto abre una lista. El clic derecho ofrece Ajustes, Buscar actualizaciones, Pausar/Reanudar Mosaico (si está activo), Instalación y ayuda, y Salir.
- **Mostrar u ocultar los elementos del escritorio.** En macOS 14 o posterior, haz clic derecho en AMSpace y marca **Ocultar iconos de Finder** (archivos, carpetas y discos) u **Ocultar widgets del escritorio**. **⌥ + clic** y **Ajustes → Barra de menús → Iconos del escritorio** solo cambian la preferencia de iconos. Cada control respeta el modo activo (escritorio normal u Organizador visual) sin mover archivos ni reiniciar Finder. Si activas **Mostrar escritorio** con una esquina, un gesto, un atajo o al pulsar el fondo, macOS puede revelar temporalmente ambos elementos sin cambiar lo que has marcado. Sal de ese modo para recuperar la visibilidad habitual.
- **Escritorio privado para grabar.** Actívalo con clic derecho en AMSpace antes de grabar o compartir toda la pantalla. Pone un fondo liso por delante de los iconos y widgets, también al usar **Mostrar escritorio**, sin tapar las ventanas que están delante. AMSpace recuerda el ajuste; vuelve a pulsarlo para recuperar el fondo anterior. No modifica archivos ni widgets. Comprueba la vista previa de tu grabador: una fuente que excluya la capa de AMSpace puede seguir mostrando el escritorio real. Activa el modo antes de empezar, deja AMSpace abierto y detén la emisión antes de cambiar pantallas, actualizar o salir.
- **Preview de escritorios.** Al mantener el cursor sobre un indicador aparece una miniatura de la distribución de ventanas, con los iconos de sus aplicaciones. Popup compacto y translúcido, sin capturar contenido ni pedir Grabación de pantalla. Se desactiva en Barra de menús. Disponible con los indicadores individuales (hasta nueve escritorios).
- **Borde de la ventana activa.** Contorno interior sin separación, con radio de esquina leído del sistema, transparente al ratón, color libre y grosor de 1 a 6 puntos, en pasos de 0,5.
- **Foco bajo el cursor.** Activa el teclado de la ventana tras detener el ratón unos 240–390 ms, incluso entre ventanas de una misma aplicación, sin cambiar su orden. Se pausa al arrastrar o mantener ⌥ y omite las propias ventanas de AMSpace. Salir de sus ajustes con el cursor permite enfocar otra app.
- **Traer al primer plano.** Ajuste independiente y desactivado inicialmente: además de enfocar, eleva la ventana sobre las demás.
- **Mosaico opcional.** Distribuciones por escritorio, agrupación de ventanas en pestañas, arrastre con previsualización y ventanas flotantes mediante atajo configurable.
- **Avisos de estado.** Al cargar una escena, una tarjeta con icono indica si AMSpace sigue trabajando, ha terminado o ha dejado ventanas sin colocar. Se oculta sola; también puedes pulsar **×** o arrastrarla hacia arriba y soltar. No quita el foco a la ventana activa.
- **Mission Control.** El panel del borde se oculta con la vista de escritorios y reaparece al volver al escritorio.
- **Inicio de sesión.** Registro con `SMAppService`, gestionado por macOS. Desactivado inicialmente.
- **Actualizaciones desde la app.** Versión instalada, búsqueda manual, avisos diarios opcionales, descarga verificada y reinicio mediante Sparkle.
- **Acerca de.** Autoría de Alberto Martín y enlaces a Instagram y X: [@amartinro](https://x.com/amartinro).
- **Preferencias persistentes.** Sin cuenta ni telemetría. Solo se conecta a GitHub al buscar o descargar actualizaciones; Sparkle utiliza auxiliares durante la instalación.
- **Icono propio.** Ventana redondeada con un espacio destacado; fuentes vectoriales y versión `.icns` incluidas.

El borde, el foco y el tiling están desactivados inicialmente: actívalos cuando hayas concedido Accesibilidad.

## Instalar

Requiere **macOS 13 Ventura o posterior**. [**Descargar el instalador más reciente**](https://github.com/amartinrojarvis/amspace/releases/latest/download/AMSpace-installer.dmg). Requiere **Apple Silicon**. Para Intel, descarga [AMSpace 1.2.11](https://github.com/amartinrojarvis/amspace/releases/tag/v1.2.11). Consulta las novedades y archivos de la [publicación oficial](https://github.com/amartinrojarvis/amspace/releases/latest).

La distribución actual está firmada **ad hoc**, sin certificado Developer ID ni notarización de Apple. Un archivo descargado puede requerir autorización explícita en Privacidad y seguridad. No desactives Gatekeeper ni SIP; también puedes compilarlo localmente.

Abre el **DMG**, arrastra AMSpace a **Aplicaciones** y lee **Léeme primero.rtf** antes de abrir la copia instalada. La ventana explica los pasos y el permiso necesario. Consulta la [guía de instalación, permisos y privacidad](docs/INSTALLATION.md). También está disponible el [ZIP](https://github.com/amartinrojarvis/amspace/releases/latest/download/AMSpace-arm64.zip).

1. Abre AMSpace. Solo aparece en la barra de menús, sin icono permanente en el Dock.
2. Haz clic derecho en el indicador de la barra y elige **Ajustes…**.
3. Pulsa **Accesibilidad…** y autoriza AMSpace en **Ajustes del Sistema → Privacidad y seguridad → Accesibilidad**. Si no aparece, añádelo con `+` desde Aplicaciones.
4. Vuelve a los ajustes de AMSpace y activa Borde, Foco o Mosaico cuando lo desees. Si macOS solicita reiniciar la app, sal y ábrela de nuevo.
5. Activa **Abrir al iniciar sesión** si lo deseas. macOS puede solicitar confirmar el ítem de inicio.

**El indicador de escritorios funciona sin Accesibilidad; cambiar de escritorio con un clic requiere ese permiso.** Solo la opción «Ocultar el recorrido entre escritorios» pide Grabación de pantalla. No se requiere Monitorización de entrada. Accesibilidad se usa para consultar ventanas, recibir cambios de foco, activar ventanas y enviar el cambio nativo al escritorio solicitado.

Si Borde, Foco o Mosaico ya estaban habilitados, conceder Accesibilidad reactiva esas funciones sin tener que mover, abrir o cerrar otra ventana. No se activan funciones que hayas dejado deshabilitadas o pausadas.

## Actualizar desde AMSpace

En ajustes → **General**, pulsa **Buscar ahora**, revisa las novedades y elige **Instalar actualización**. AMSpace descarga, comprueba la firma, sustituye su paquete y se reinicia conservando tus preferencias. Si no hay novedades, lo indica. Puedes activar **Buscar actualizaciones automáticamente** para recibir avisos diarios; no se instala sin tu intervención.

El menú **Acerca de…** incluye la versión, autoría y el historial de versiones. La firma Ed25519 protege tanto el catálogo como los archivos; la clave privada permanece en el Llavero del desarrollador. Es independiente de la firma de Apple: mientras los paquetes sean ad hoc, macOS puede exigir renovar Accesibilidad tras actualizarlos.

## Compilar

Instala las herramientas de línea de comandos de Xcode y Rust con Cargo. Después:

```sh
git clone https://github.com/amartinrojarvis/amspace.git
cd amspace
./scripts/check.sh
./scripts/bundle.sh
open dist/AMSpace.app
```

Compilación para Apple Silicon

```sh
rustup target add aarch64-apple-darwin
./scripts/bundle.sh
```

La batería E2E se ejecuta con `./scripts/e2e.sh dist/AMSpace.app/Contents/MacOS/amspace`, después de compilar. Requiere sesión gráfica y Accesibilidad; usa ventanas desechables y comprueba que las preferencias no cambian. Los escenarios que cambian Spaces o inyectan entrada global se activan expresamente, con la app normal cerrada. No sustituyen las pruebas físicas de otras pantallas o equipos. [Escenarios, resultados y condiciones](docs/DEVELOPMENT.md).

Para generar el instalador guiado desde ese bundle: `./scripts/dmg.sh`. Produce `dist/AMSpace-installer.dmg` y necesita una sesión de Finder durante el empaquetado. El usuario final no necesita herramientas de desarrollo ni permiso de Automatización. [Detalles de instalación y permisos](docs/INSTALLATION.md).

La aplicación en ejecución es Rust + AppKit/Core Animation. `scripts/icon.swift` y `scripts/dmg-background.swift` son herramientas de desarrollo para dibujar el icono y el fondo del instalador; no forman parte del ejecutable. El empaquetado descarga Sparkle 2.10.1 desde su repositorio oficial y verifica un SHA-256 fijado antes de integrarlo. Las dependencias directas de Rust son `objc2`, `objc2-foundation`, `block2` y `libc`; las versiones están fijadas en Cargo.lock.

Para regenerar los iconos: `./scripts/make-icon.sh`. El empaquetado local usa firma ad hoc por defecto. Para una distribución con Developer ID y notarización, consulta [Firma de Apple](docs/UPDATES.md#firma-de-apple).

## Uso y comportamiento

El clic izquierdo selecciona el escritorio pulsado; pulsar el escritorio actual no hace nada. Elegir **Ajustes…** en el menú de clic derecho abre el panel sin cambiar de escritorio. La navegación no abre Mission Control y respeta el ajuste de desplazamiento natural. Para un destino lejano recorre los espacios intermedios y confirma cada cambio. El foco automático y el borde se pausan durante esa transición. La navegación no modifica los atajos ni la configuración del sistema.

Los ajustes se organizan en **Ventanas**, **Barra de menús**, **Mosaico**, **Atajos** y **General**. En Barra de menús elige Iconos y configura cada escritorio con su menú; puedes mezclar símbolos y números. Las elecciones se guardan por ID del escritorio, no por su posición, para acompañarlo al reordenarlo. Un escritorio nuevo obtiene su propia elección inicial.

La ventana aprovecha el área útil de la pantalla y todas las páginas utilizan el ancho disponible, sin reducir el tamaño del texto ni de los controles. Las páginas largas y la lista de escritorios solo necesitan desplazamiento cuando su contenido no cabe.

En Ventanas, **El foco sigue al cursor** mueve el foco del teclado; **Traer al primer plano** controla por separado la elevación. Una ventana parcialmente cubierta puede recibir el teclado al pasar por su parte visible sin apartar las ventanas que la cubren.

| Estado | Indicador |
|---|---|
| Escritorio 1 de 3 | `1 · ·` |
| Escritorio 2 de 3 | `· 2 ·` |
| Diez o más escritorios | `2 / 12` |
| Aplicación a pantalla completa | `▣` |
| API de escritorios no disponible | `—` |

Los números son relativos a los escritorios normales de la pantalla que contiene el puntero, en el orden de Mission Control; si el puntero no resuelve, se usa la pantalla del escritorio activo de WindowServer. Con Spaces por pantalla, cada monitor numera sus propios escritorios. Las ventanas a pantalla completa no se cuentan como escritorios normales. El orden puede cambiar si macOS tiene activado reordenar Spaces por uso reciente.

El borde sigue la ventana enfocada por AMSpace y respeta su posición en la pila; fuera de ese seguimiento, usa la ventana normal delantera de la aplicación activa; distingue ventanas de una misma app y recibe eventos de creación y cierre. No rodea la propia ventana de ajustes de AMSpace.

Los ajustes admiten navegación con teclado y etiquetas de Accesibilidad. Con la app activa: `⌘,` abre ajustes, `⌘W` cierra su ventana y `⌘Q` sale. Cerrar los ajustes deja el indicador en funcionamiento.

Al abrir Ajustes, el panel aparece en primer plano en el escritorio actual, sin quedar fijado encima de las demás ventanas. En **Ventanas → Color** y **Barra de menús → Fondo del widget**, el menú ofrece diez tonos, incluido el **naranja (ámbar)** original. Elegir un tono lo aplica directamente. **Personalizado…** o un clic en la muestra abre la paleta nativa de macOS; cerrarla sin elegir no cambia la preferencia.

En **Ajustes → Mosaico → Distribuciones predeterminadas** puedes elegir una de las ocho plantillas para las pantallas apaisadas y otra para las verticales. Se utiliza la orientación del área útil de cada pantalla, también al trasladar una ventana a otro escritorio o monitor. Sin configurar, ambas usan Espiral. Las plantillas elegidas expresamente por escritorio/pantalla, incluidas las distribuciones guardadas que hayas aplicado, tienen prioridad y no se sustituyen al cambiar estos valores. Los cambios se aplican a los escritorios sin plantilla propia mediante la reconciliación existente; con Mosaico desactivado o pausado, no mueven ventanas.

**Animar colocaciones** (`tile.animate`) controla las animaciones decorativas. En **Ajustes → Mosaico → Colocación y gestos**, activa **Rebote suave al redimensionar** para que la ventana retroceda hasta cinco puntos y se asiente en su tamaño final. Se aplica a cambios de tamaño del mosaico y al soltar un borde ya ajustado. Viene apagado. Desactivar las animaciones o activar **Reducir movimiento** lo suspende y conserva la preferencia. Si reeliges el escritorio activo, **Borde al reelegir el escritorio** (`flash`) permite apagar la confirmación roja, independiente del mosaico.

El borde de foco sigue el marco real de la ventana, sin rebote ni un segundo contorno durante la colocación. Se oculta al abrir Ajustes para no dibujarse sobre el panel.

Si una ventana no entra en el grid, déjala seleccionada en su aplicación y abre **Ajustes → Mosaico → Diagnosticar ventana…**. La hoja distingue falta de permisos, excepción por app, ventana flotante, restricciones de tamaño e inventario pendiente. Ofrece la acción correspondiente sin ejecutarla por defecto. Si cambia la ventana antes de aceptar, no actúa sobre su sustituta.

En el selector, la vista previa de cada plantilla identifica las ventanas por el icono de su aplicación, sin leer el contenido. Las escenas resumen ventanas y grupos en la pantalla principal. Las teclas de tarjeta, flechas, Intro y Esc funcionan sin ratón. Con **Aumentar contraste**, la selección tiene un contorno más grueso; con VoiceOver activo, los avisos anuncian su texto sin robar el foco.

**Escenas de trabajo → Guardar variante actual** actualiza la escena seleccionada para una pantalla (Portátil) o varias (Estación). Las dos variantes comparten nombre y atajo. Solo se captura y restaura el escritorio visible de la **pantalla principal de macOS**, independientemente de dónde esté el puntero. Si solo existe una variante nueva, se ajusta al área útil de la principal. Las escenas antiguas solo se aplican si incluyen esa pantalla; si no, guarda una variante explícita. Conectar un monitor no carga nada. Antes de actuar, el diálogo cuenta las ventanas que se reutilizarán, abrirán o minimizarán; nunca se cierran documentos.

**Ajustes → Atajos → Deshacer organización** recupera la última plantilla, agrupación o colocación de escena de esta sesión. Puedes activar y personalizar su atajo. No es un historial de documentos: no cierra aplicaciones que se hayan abierto durante la carga. Si cambiaron el escritorio, las ventanas o sus posiciones, puede rechazar la operación en lugar de sobrescribir tu trabajo.

### Actividad en segundo plano

**En macOS 27.3 y posteriores** se mantienen los avisos y se conservan las reglas guardadas. El sistema rechaza el envío silencioso y AMSpace desactiva «Mover ventanas ya visibles». La configuración de traslados automáticos que se describe a continuación se aplica donde está disponible el puente nativo.

Actívala en **Ajustes → Ventanas → Actividad en segundo plano**. Requiere Accesibilidad y funciona también con Mosaico desactivado. Al pausar Mosaico se suspenden los traslados automáticos. **Mover ventanas ya visibles** permite corregir el destino tras la apertura como último recurso. Desactívalo para recibir solo los avisos.

- Si una aplicación en segundo plano abre una ventana y sus otras ventanas normales identificables comparten un escritorio oculto, AMSpace intenta enviarla allí. Al arrancar una aplicación también puede usar el escritorio de su proceso padre directo si se identifica sin ambigüedad.
- En **Reglas por aplicación**, selecciona la aplicación que recibe la ventana y un escritorio. Por ejemplo, si trabajas en el 1 y quieres que GridCraft abra en el 3, selecciona **GridCraft → Escritorio 3**. Se aplica también a las ventanas de GridCraft que abras tú. Si un agente necesita interactuar con la ventana en primer plano, elige **Nunca mover** en la aplicación receptora para excluirla de estos traslados. Elige **Automático** para quitar la regla. El menú incluye las aplicaciones abiertas y las reglas guardadas.
- Elige **Pulso y punto**, **Punto** o **Sin aviso**. Con Reducir movimiento se usa un punto fijo. La marca desaparece al visitar el escritorio. Con aviso y vista previa habilitados, puedes destacar los marcos nuevos al pasar el puntero por el indicador.

Solo se envían ventanas normales redimensionables a un escritorio oculto de la misma pantalla. Una ventana que ya está en un escritorio oculto puede generar un aviso sin moverse. AMSpace no sigue el traslado. macOS puede mostrar la ventana o activar la aplicación antes de avisar. Si otra app abre un documento mediante un servicio del sistema, el origen puede perderse. En caso de duda, usa una regla para la aplicación que abre el documento.

#### Apertura desde un agente

Una automatización que controle la apertura puede comunicar el origen **antes** de lanzar una aplicación o abrir un archivo. Usa el PID o identificador de bundle de la aplicación de origen y una ruta absoluta. Por ejemplo, desde el repositorio compilado con `./scripts/bundle.sh`:

```sh
dist/AMSpace.app/Contents/MacOS/amspace --open-from "$PID_ORIGEN" "$RUTA_ABSOLUTA"
```

La orden pide a macOS abrir en segundo plano con `open -g`. Sigue adelante aunque AMSpace esté cerrado, el origen sea ambiguo o el traslado no sea posible. El resultado de la orden indica si macOS aceptó la apertura. No confirma en qué escritorio se dibujó la ventana ni que un agente que requiera el primer plano vaya a poder trabajar con ella. Las aperturas realizadas directamente por otras aplicaciones no usan este mecanismo automáticamente.

### Pestañas y ayudas

- **Clic derecho o Control-clic en una pestaña:** **Colocar en…** permite elegir su posición independiente; también puedes separar del grupo, hacer flotante, mover a otro grupo del mismo escritorio y pantalla, o cerrar la ventana. El cierre respeta las confirmaciones de guardar de la aplicación; no fuerza su terminación.
- **Atajos configurables en Ajustes → Atajos:** pestaña anterior, siguiente y separar la activa. Inicialmente desactivados; sus combinaciones propuestas son `⌃⌥←`, `⌃⌥→` y `⌃⌥D`. La edición rechaza conflictos internos sin perder la configuración anterior.
- **Pausar Mosaico:** botón siempre visible en la barra lateral de Ajustes y acción en el menú de pestañas. Conserva la distribución, cancela las colocaciones pendientes y detiene su temporizador y monitor de arrastre. Mientras está pausado no se reorganizan ni trasladan ventanas desde AMSpace. Borde, foco y navegación de escritorios siguen siendo independientes. La pausa dura hasta reanudar o cerrar la app; no cambia la preferencia de activación.
- **Ayuda inicial desactivable:** instalación, permisos, privacidad y gestos en una ventana nativa. Se puede volver a abrir desde General → Instalación y ayuda. La casilla «Mostrar ayudas en los primeros usos» controla las ayudas iniciales, no los avisos de error.
- **Motivos concretos:** durante el arrastre, un destino incompatible explica su límite de pestañas o tamaño mínimo sin resaltarse como válido. Las operaciones rechazadas muestran un aviso temporal incluso con Ajustes cerrado. No hay sondeo nuevo para la guía, los menús o los avisos.
- **Color integrado:** la pestaña activa utiliza el color elegido para el borde, oscurecido solo cuando hace falta para mantener el contraste del título y del cierre. El icono conserva sus colores originales sobre una base neutra. El color se calcula al cambiar la preferencia y se aplica a los controles existentes, sin sondeo ni consultas adicionales de títulos.

La agrupación conserva el límite configurable de **5 pestañas** por defecto (2–20), la barra exterior y la separación por arrastre. Reducir el máximo no disuelve grupos existentes.

## Eficiencia

- En reposo normal, sin sondeo de ventanas con foco automático y Mosaico desactivados. La búsqueda automática de versiones, opcional y desactivada inicialmente, se programa una vez al día.
- Spaces se consulta al cambiar de escritorio, aplicación o pantalla y al abrir ajustes. Con cobertura nativa completa, Mosaico se activa por eventos y plazos de operaciones pendientes. Si falta cobertura o macOS no identifica el escritorio, utiliza una única comprobación compartida de respaldo.
- El borde identifica la ventana por su ID de WindowServer. El movimiento se aplica directamente desde la notificación del compositor, sin redibujar ni esperar a Accesibilidad. El tamaño se actualiza en el siguiente turno del hilo principal, sin demora artificial; no hay un bucle de animación permanente.
- El foco bajo el cursor despierta al mover o soltar el ratón y comprueba la pausa con un temporizador tolerante de 80 ms. Cuando confirma el foco, agota los intentos para esa posición o detecta entrada segura, aparca el temporizador. Si macOS no permite instalar los monitores de eventos, conserva la comprobación temporizada.
- «Mostrar escritorio», incluida la esquina activa, suspende tiling, foco y borde. Las ventanas nuevas quedan flotantes al volver; los mosaicos anteriores conservan su distribución por pantalla/escritorio. En macOS reciente se detecta la presentación de WindowManager desde los metadatos del compositor, con comprobación de salida solo mientras está activa.
- Los menús abiertos conservan el seguimiento de teclado aunque el cursor salga de su área. Modales, ventanas de Obtener información, Inspector y progreso de copia de Finder, la Utilidad de Compresión y los paneles de servicio del sistema (Abrir/Guardar y Vista de Safari) quedan fuera del mosaico: conservan su posición y tamaño y no ocupan una celda.
- La animación del mosaico y el marco de confirmación no añaden sondeo: los fotogramas los produce el temporizador ya existente y el marco usa dos entregas diferidas únicos, reemplazables con un nuevo clic.
- Las confirmaciones de autenticación, permisos y pagos que AMSpace reconoce en pantalla tienen prioridad. AMSpace retira sus paneles y suspende el foco, los atajos y la colocación automática hasta que el aviso se cierra. Los servicios temporales de selección de archivos, Vista Rápida, avisos y progreso quedan fuera del mosaico y las escenas. Un aviso ordinario en segundo plano permite seguir trabajando.
- En la **App Store**, la confirmación de una descarga puede abrirse dentro de la propia ventana. Mientras la tienda está delante, AMSpace oculta el borde y evita que el puntero por sí solo cambie de aplicación. Puedes cambiar con un clic o con ⌘Tab. La ventana principal conserva su lugar en el mosaico.
- El foco bajo el cursor se pausa durante la entrada segura de macOS y respeta los campos de contraseña, diálogos modales, hojas y vídeo a pantalla completa en primer plano. Para cambiar de ventana durante la reproducción, haz clic en ella.
- Mientras **Vista Rápida** tiene el foco en Finder, pasar el puntero sobre la vista previa o la carpeta no cambia el foco. Puedes hacer clic en otro archivo o pulsar Espacio para cerrar la vista previa.
- Los segmentos de la barra conservan los botones y acciones accesibles nativos, con dibujo directo de sus títulos para evitar que las instantáneas de AppKit provoquen repintados continuos. La lectura de metadatos reutiliza claves constantes y recorre las listas nativas sin copiarlas a vectores temporales.
- Se suspende el foco y se oculta el borde al dormir la pantalla, suspender el equipo o desactivar la sesión.
- Compilación optimizada con LTO, eliminación de símbolos y un único codegen unit.

Consulta [VALIDATION.md](docs/VALIDATION.md) para las mediciones locales y el alcance real de las pruebas; no son una garantía para todos los equipos.

## Limitaciones conocidas

macOS no ofrece una API pública para enumerar todos los Spaces. El módulo `spaces.rs` consulta metadatos mediante funciones privadas de SkyLight resueltas en ejecución. El envío de ventanas a otro escritorio usa, cuando está disponible, el puente de WindowManager; su entrada se localiza por el nombre exacto en la tabla Mach-O de la imagen cargada, sin escanear instrucciones ni modificar memoria. No inyecta código, no modifica Dock y no requiere desactivar SIP. Si Apple cambia esas funciones o sus datos, el indicador presenta `—` y el resto de ajustes continúa disponible. El borde también utiliza funciones privadas para recibir eventos de ventana, consultar radios y mover únicamente su propio panel. El borde no modifica la geometría de las ventanas de otras apps; el mosaico y los traslados sí la ajustan mediante Accesibilidad. Por esas dependencias, esta versión está pensada para distribución directa, no para la Mac App Store.

- Al añadir, eliminar o reordenar escritorios sin cambiar de Space, el indicador puede actualizarse en el siguiente cambio de aplicación/escritorio o al abrir sus ajustes.
- La geometría y el orden del borde se leen de WindowServer, con notificaciones AX como respaldo si la API privada no está disponible. Algunas apps y versiones de macOS pueden exponer metadatos o notificaciones incompletos. El código limita los tiempos de espera AX.
- El foco se aplica solo a ventanas estándar; se omiten diálogos, menús, escritorio y ventanas de AMSpace. Activación y elevación son independientes. La activación sin elevar usa símbolos opcionales de SkyLight y puede no estar disponible si Apple los modifica; no requiere desactivar SIP.
- El borde es un panel independiente: no se inyecta dentro de otras apps. El movimiento usa una ruta directa del compositor y el redimensionado es reactivo; no se garantiza sincronía atómica con todos los fotogramas de otra aplicación. Mission Control, Stage Manager, apps de ventanas flotantes y animaciones de pantalla completa pueden presentar transiciones visuales. El borde no intenta integrarse con sus animaciones privadas.
- El inicio de sesión requiere un paquete `.app` instalado. `cargo run` no es un método de instalación.
- Tras recompilar con firma ad hoc, macOS puede requerir **eliminar AMSpace de la lista de Accesibilidad y añadir de nuevo la copia de Aplicaciones**. Apagar y encender el interruptor no siempre renueva la firma guardada. En versiones recientes del sistema el panel puede llamarse «Control de dispositivos y acceso a datos».

## Desarrollo

```sh
./scripts/check.sh                         # formato, Clippy, pruebas y plist
./scripts/bundle.sh             # compila, empaqueta y verifica la firma
dist/AMSpace.app/Contents/MacOS/amspace --diagnose
python3 scripts/benchmark.py <PID> --seconds 20
swift scripts/benchmark-status.swift --baseline # reproducción aislada, siete segundos
swift scripts/benchmark-status.swift            # dibujo optimizado, siete segundos
```

[Guía para agentes](AGENTS.md) · [Desarrollo y diagnóstico](docs/DEVELOPMENT.md) · [Contratos nativos y regresiones](docs/NATIVE_INVARIANTS.md) · [Arquitectura](docs/ARCHITECTURE.md) · [Validación y pruebas manuales](docs/VALIDATION.md) · [Licencia MIT](LICENSE)

Especificación, criterios de aceptación y límites de medición de la candidata: [PRD 0.10 — respuesta nativa del mosaico](docs/PRD_0.10.md).

Las preferencias viven en el dominio `io.github.amartinrojarvis.amspace` de `NSUserDefaults`. Para desinstalar: desactiva inicio de sesión, sal de la app, elimina AMSpace de Aplicaciones y retira su permiso de Accesibilidad si lo deseas.

## Autoría

Creado por **Alberto Martín** · [Instagram @amartinro](https://www.instagram.com/amartinro/) · [X @amartinro](https://x.com/amartinro).

[Publicación de actualizaciones](docs/UPDATES.md) · [Licencia de Sparkle](docs/SPARKLE-LICENSE.txt) · [Atribución de foco y puente de ventanas de yabai](docs/YABAI-LICENSE.txt) · [Licencia del protocolo de gestos de iss](docs/ISS-LICENSE.txt) · [Atribución de strafe](docs/STRAFE-LICENSE.txt)

## Enviar feedback

En **Ajustes → General → Enviar feedback…**, o desde el menú de la app, se abre un panel nativo con el correo visible y seleccionable. **Preparar correo** abre un borrador en el cliente predeterminado: revísalo y envíalo tú mismo. No se adjuntan diagnósticos automáticamente. Si no tienes un cliente configurado, usa **Copiar dirección** y escribe desde tu webmail. AMSpace no envía el mensaje ni añade servicios en segundo plano.

## Tiling por escritorio

Actívalo en **Ajustes → Mosaico** después de conceder Accesibilidad. El interruptor general activa el gestor; el segundo permite excluir el escritorio actual. Cada escritorio conserva su plantilla por ID, aunque se reordene en Mission Control. Las pantallas visibles se gestionan de forma independiente y se respeta su área útil (Dock y barra de menús).

- **Espiral (predeterminada):** divisiones sucesivas en sentido horario. Las preferencias antiguas de Dwindle pasan a Espiral.
- **Cuadrícula simétrica:** filas y columnas equilibradas; la última fila aprovecha el ancho completo.
- **Principal centrada:** principal con dos tercios del ancho, a toda altura, y hasta dos secundarias apiladas a cada lado. Las secundarias alternan izquierda y derecha; si hay más de cuatro secundarias, se subdividen las dos filas de cada lado. Con una ventana se aprovecha toda el área; con dos se reserva el lateral libre para mantener la principal centrada. Los mínimos de las apps y la rejilla pueden ajustar las proporciones.
- **Centrada XL:** principal con dos tercios del ancho y tres secundarias apiladas a cada lado (siete ventanas).
- **Principal vertical:** principal centrada con dos tercios del alto y dos secundarias arriba y dos abajo (cinco ventanas). Se mantienen esas orientaciones aunque se apliquen en otra pantalla.
- **Principal y secundarias:** ventana principal al 60 % del ancho y columna de ventanas secundarias; se apila en pantallas verticales.
- **3 / 4 divisiones:** tres o cuatro columnas en una pantalla horizontal y tres o cuatro filas en una vertical. Si hay menos ventanas, ocupan las divisiones disponibles sin huecos; si hay más, se reparten dentro de ellas.

Arrastra una ventana tiled por su barra de título para intercambiarla con el hueco de otra ventana del mismo escritorio. Se respeta la rejilla virtual de la plantilla, incluso cerca de sus bordes y tras elegirla desde el atajo: no se crean divisiones nuevas durante esa recolocación. La vista previa muestra el hueco de destino y coincide con el resultado al soltar. Si los tamaños mínimos no permiten el intercambio, se conserva la distribución anterior. En un traslado entre monitores, la colocación inteligente sigue ofreciendo divisiones de llegada en los bordes.

Con **Agrupar como pestañas** activo, soltar en el tercio superior de un hueco añade la ventana arrastrada a ese hueco como una pestaña más: las dos comparten un único hueco y una de ellas queda visible, la otra conserva su geometría exacta para que al seleccionarla no haya un segundo ajuste. Soltar en los dos tercios inferiores sigue intercambiando huecos como siempre. La tira vive en el modelo del mosaico; las pestañas nativas de cada aplicación (su `AXTabGroup`) siguen usando su propio mecanismo.

**Apilar sin arrastrar.** Si una app no deja agarrar la ventana, actívala y haz clic derecho en el indicador de AMSpace. En **Apilar con…**, elige la ventana de destino. Por ejemplo, con Brave activo elige ChatGPT. Ambas ventanas deben formar parte del mosaico del mismo escritorio y pantalla, con **Agrupar como pestañas** activo. Si cambia el foco o el reparto mientras eliges, vuelve a abrir el menú.

**Privacidad del arrastre.** Con Mosaico activo, AMSpace observa la pulsación, el arrastre y el soltado del botón principal. Este seguimiento es pasivo, no intercepta clics, no escucha el teclado ni guarda trayectorias. La guía requiere que la ventana se mueva realmente. Seleccionar texto o mover el cursor por sí solo no activa un destino.

Al arrastrar entre huecos del mismo mosaico, el destino muestra **las dos zonas a la vez**: «Apilar como pestaña» en el tercio superior e «Intercambiar posiciones» debajo. Un separador marca el límite real, la zona activa resalta y los iconos llegan a **72 pt**, adaptándose a huecos pequeños. Las acciones que no caben aparecen como no disponibles. El indicador no intercepta el ratón ni cambia las reglas de soltado.

Desde la versión 0.9.8 las pestañas se sitúan en una barra oscura translúcida de **22 puntos**, **por encima del borde superior de la ventana**, con 4 puntos de separación. El mosaico reserva ese espacio dentro del hueco: no tapa los controles de la aplicación, las ventanas vecinas ni el menú. La pestaña activa queda resaltada; los grupos de una sola ventana recuperan todo el alto.

Si seleccionas una pestaña con el ratón o con el atajo de anterior/siguiente, la selección tiene prioridad sobre el foco bajo el cursor. No hace falta apartar primero el puntero de la ventana anterior: el foco automático se reanuda cuando lo mueves.

Haz clic en una pestaña para activar y elevar esa ventana. **Arrástrala dentro de la barra para reordenarla**: una marca indica la posición de inserción, sin cambiar la ventana activa ni su tamaño. **Fuera de la barra, elige un hueco de la plantilla**: la previsualización sigue el puntero y soltar confirma esa posición, también con una pestaña inactiva. Puedes soltarla directamente en el mosaico visible de otra pantalla, incluso si está vacío; no hace falta separarla primero. El tercio superior de otro hueco permite apilarla allí si **Agrupar como pestañas** está activo; la parte inferior permite colocarla como ventana independiente. Solo se resaltan propuestas que respetan los mínimos de las aplicaciones y el límite del grupo. Volver a la barra antes de soltar sigue siendo reordenar; soltar fuera de un área válida cancela. Un movimiento menor de 6 puntos sigue siendo un clic. Si no caben todos los títulos, desplaza horizontalmente la tira; durante el arrastre, mover el puntero junto a sus extremos desplaza el contenido. Las agrupaciones y su orden duran la sesión, no se guardan como parte de las plantillas.

El **asa de la pestaña** y el cursor de mano indican dónde agarrarla; también puedes arrastrar desde su título. Mantén **⌥** fuera de la barra para colocarla como ventana independiente incluso en el tercio superior; al soltar ⌥ vuelve la agrupación normal. Se respeta el modificador del evento de soltado, no el del último hover. La zona flotante y la reordenación siguen funcionando igual.

Como alternativa al arrastre, **Colocar en…** ofrece todas las posiciones finales de la plantilla. Las que no caben muestran el motivo y están deshabilitadas. Si la distribución o el área cambian mientras está abierto el menú, la selección antigua se rechaza en vez de colocar la ventana en otra posición.

También puedes llevar la pestaña hasta **Hacer flotante**, en el centro superior de la pantalla de su pila, y soltar: sale del grupo con el tamaño y centrado de una flotante. Funciona aunque no quepa otro hueco tiled. Volver a la barra antes de soltar sigue siendo reordenar. El ajuste **Zona superior: flotante / mosaico** desactiva ese destino.

Las barras conservan sus paneles y controles en el escritorio de su grupo, sin retirarlos durante la pausa de cambio de Space. macOS gestiona su visibilidad en cada escritorio. Si no se puede comprobar la pertenencia nativa, se conserva la ocultación segura durante la transición; nunca se deja una barra interactiva en un escritorio ajeno. Pausar Mosaico, Mostrar escritorio y Mission Control siguen ocultándolas.

Desde **0.9.9**, cada pestaña incorpora una **×** para solicitar el cierre de su ventana, no solo separarla del grupo. Se utiliza el cierre normal de la aplicación, sin forzar la salida ni descartar documentos. Si la pestaña estaba oculta se selecciona antes, para mostrar cualquier aviso de guardar. Cancelar ese aviso conserva la ventana; la pestaña solo se retira cuando se confirma el cierre. Soltar fuera de la × cancela el clic.

En **Ajustes → Mosaico → Máximo de pestañas** se configura el límite por grupo: **5 por defecto**, entre 2 y 20. Reducirlo no deshace los grupos existentes: impide añadir nuevos miembros a los que ya alcanzan el límite.

Desde **0.9.10**, alineación a la izquierda con 8 puntos de margen de forma predeterminada, o centrada desde **Ajustes → Mosaico → Alineación de pestañas**. El fondo oscuro translúcido se limita a la tira, con esquinas redondeadas, borde tenue y sombra discreta. La × se muestra en la pestaña activa y al pasar el cursor por las demás, sin desplazar el título ni cambiar el área de cierre. El seguimiento usa eventos nativos, sin añadir sondeo ni animaciones continuas.

Puedes arrastrar entre monitores visibles, incluso con orientaciones, resoluciones y escalas distintas. Cada pareja monitor/escritorio mantiene su propio árbol; se usa el área útil en puntos de macOS y se respetan Dock, menú y márgenes. Espiral y Principal comienzan apiladas en pantallas verticales. También se separan las distribuciones cuando macOS comparte un Space entre monitores. También puedes enviar la ventana activa a otro escritorio desde Atajos, según las condiciones descritas en Atajos. Las flotantes permanecen fuera de esta colocación hasta devolverlas explícitamente al mosaico.

**⌃⌥Espacio** abre **Plantillas** y **Escenas de trabajo** en dos secciones en el monitor del cursor. Pulsa la tecla de una tarjeta: **1–9, 0** aplica una plantilla; **A, S, D, F, G, H** abre la confirmación de una escena. También puedes previsualizar con el ratón o las flechas y elegir con un clic o **Intro**. Las plantillas incompatibles con las ventanas actuales aparecen deshabilitadas. **Esc**, repetir el atajo o un clic fuera cierran el selector. La elección de plantilla se guarda por monitor y escritorio, incluso cuando varios monitores comparten un Space.

En **Atajos → Sugerencias… → Buscar atajos libres**, AMSpace consulta los atajos de sistema y prueba reservas globales exclusivas en ese Mac. Elige una sugerencia y pulsa **Usar sugerido**; vuelve a reservarse al aplicarla. La comprobación no puede enumerar todos los atajos internos de otras apps. Las sugerencias deben buscarse en el ordenador donde se usarán.

Cada sección tiene su propia paginación: **Re Pág/Av Pág** recorre plantillas, **Mayús + Re Pág/Av Pág** recorre escenas y **L** abre la biblioteca completa de escenas. Configura el atajo global en **Atajos → Selector de plantillas**.

La miniatura «Ahora» muestra la distribución vigente de los huecos en la pantalla indicada. Al recorrer plantillas, el contorno sobre el escritorio muestra el resultado previsto sin mover ventanas. Elegir una escena abre una única confirmación para la **pantalla principal**, con los recuentos de reutilización, apertura y minimización. Las sobrantes se minimizan, no se cierran; primero se comprueban los marcos y el orden de los apilamientos.

**⌃⌥T** alterna la ventana activa entre flotante y tile. En los ajustes puedes elegir modificadores y tecla entre las combinaciones disponibles. Carbon registra el atajo para que no llegue simultáneamente a la aplicación enfocada; un conflicto se indica en ajustes. Una flotante permanece flotante aunque la muevas o redimensiones: solo vuelve al tile mediante una acción explícita. Desactivar el gestor o excluir un escritorio restaura la geometría guardada de sus ventanas.

También puedes **arrastrar una ventana al recuadro que aparece en el centro superior de la pantalla**: muestra **Hacer flotante** o **Volver al mosaico** según su estado. Lleva el cursor dentro; el recuadro se resalta y **soltar confirma**. Salir del recuadro cancela esa acción: el arrastre ordinario mantiene su comportamiento de colocar/apilar/intercambiar. Solo aparece al mover realmente una ventana, no al seleccionar contenido ni redimensionar. Sustituye a la agitación y puede deshabilitarse en **Ajustes → Mosaico → Zona superior: flotante / mosaico**. Reutiliza las animaciones existentes y no añade un temporizador en reposo.

Si el tamaño mínimo de una ventana nueva le impide entrar en el mosaico, también puedes arrastrarla a **Hacer flotante**. Las demás ventanas conservan su distribución. Funciona con las ocho plantillas.

Si la plantilla no tiene espacio suficiente para recuperarla, la ventana sigue flotante y se muestra un aviso; no se fuerza un tamaño ilegible ni se pierde su posición.

Al pasar explícitamente a flotante, mediante el atajo, la zona superior o el menú de una pestaña, la ventana se centra en el área útil de su pantalla y adapta su tamaño: amplía las pequeñas y deja margen alrededor de las muy grandes, respetando los límites de la aplicación. No añade sondeo ni temporizadores. Las ventanas abiertas durante «Mostrar escritorio» quedan flotantes sin esta recolocación; las que ya eran flotantes conservan su estado y geometría al volver al mosaico.

El borde y el foco bajo el cursor siguen funcionando; el mosaico no activa ni eleva ventanas al distribuirlas. Se excluyen diálogos, ventanas no redimensionables, minimizadas, pantalla completa, ventanas propias y ventanas asignadas a todos los escritorios. Algunas aplicaciones imponen tamaños mínimos: las divisiones se ajustan conservando la plantilla. Si una ventana nueva no cabe, queda fuera y el resto se sigue distribuyendo. El gestor vuelve a intentar incorporarla cuando hay espacio; también puedes elegir otra plantilla.

Esta es una adaptación nativa de la interacción de [Omarchy/Hyprland](https://github.com/omacom/omarchy/blob/master/default/hypr/bindings/tiling.lua), no un compositor Hyprland: no incluye pseudotiling, scratchpads ni todos sus atajos. Las plantillas y ajustes persisten; el árbol activo, el orden, los grupos y las ventanas flotantes son estado de la sesión.


### Redimensionado y aplicaciones flotantes

Arrastra un borde o esquina de una ventana tiled: macOS controla la ventana durante el gesto y AMSpace calcula las divisiones desde su geometría inicial. Si activas **Previsualizar al redimensionar**, muestra el reparto propuesto; al soltar confirma la proporción y coloca las vecinas. Los límites exteriores permanecen fijos y se respetan los mínimos de cada aplicación, además del mínimo de 120 × 90 puntos por hoja. Seleccionar una plantilla, incluso la actual, reconstruye su reparto inicial. Cerrar una ventana conserva las proporciones ajustadas de las demás divisiones; su hermana ocupa el hueco liberado.

**Ajustes → Mosaico → Bordes magnéticos** viene activado. El filamento marca una posición fija: **un tercio, la mitad o dos tercios**, en vertical u horizontal, cuando el reparto cabe. Al acercarte, el borde real de la ventana se atrae hacia esa referencia y rebota brevemente; si sigues tirando, cede hacia el puntero. El filamento puede atenuarse, pero no se desplaza ni se dibuja encima del contorno. Una rejilla explícita conserva sus pasos. Un trackpad compatible puede dar un toque de alineación. **Reducir movimiento** quita el rebote y el destello; apagar el imán conserva la previsualización y el ajuste de las vecinas.

**Ajustar vecinas durante el arrastre** es independiente de la guía y del imán y está apagado de fábrica. Con la opción apagada, las vecinas esperan a que sueltes; con ella activa, el mosaico puede ajustar las vecinas visibles durante el gesto. Si una aplicación no admite el ajuste provisional, AMSpace vuelve al arrastre nativo y verifica el reparto al soltar.

En **Mosaico → Apps flotantes… → Añadir aplicación…**, selecciona una aplicación instalada. El listado permite quitar reglas y se conserva entre reinicios. Cada regla se identifica por el bundle ID de la aplicación y se aplica cuando el gestor incorpora una ventana nueva; no modifica retroactivamente las ya gestionadas. El atajo o la zona superior permiten devolver al tile una ventana concreta sin eliminar la regla de su aplicación.


El gestor comprueba la geometría real al reajustar: una animación interrumpida no deja su destino marcado como completado. La expansión vuelve a aplicarse después de colocar la ventana, evitando tamaños limitados por su posición anterior. Al retirar tiles, las restantes ocupan el área útil completa, respetando los márgenes y gaps. Si una división produce tiles demasiado pequeños se ajustan sus proporciones dentro de la plantilla elegida; los límites impuestos por aplicaciones se notifican sin reintentar indefinidamente.

El mosaico se activa al recibir un evento o al vencer un plazo pendiente de confirmación. Un atajo de AMSpace no espera al siguiente movimiento de ratón; si otra app cambia la geometría con su teclado, AMSpace sigue el cambio de ventana, no las teclas que escribes. Con cobertura nativa completa no hay temporizador de mosaico en reposo; con cobertura incompleta queda una comprobación de respaldo, no un reloj por ventana. El compositor de macOS presenta las ventanas: AMSpace no captura ni replica su contenido.


### Rejilla virtual y distribución guardada

En **Mosaico → Rejilla y distribución…** puedes activar el ajuste a una rejilla virtual. Valores iniciales: **120 columnas × 6 filas**, configurables entre 2–240 columnas y 2–60 filas. Pulsa **Aplicar rejilla** tras editar. Se ajustan las divisiones compartidas, respetando gaps y tamaños mínimos, no cada ventana por separado. Si una alineación no cabe por los mínimos de un subárbol, prevalece el mínimo.

**Guardar distribución** conserva plantilla, proporciones, estructura y rejilla por escritorio. **Restaurar distribución** usa posiciones lógicas y requiere el mismo número de ventanas; no distingue aplicaciones.

Para guardar una escena, abre **Ajustes → Mosaico → Gestionar escenas…**, escribe un nombre y pulsa **Guardar escena actual** (o **Intro**). Guarda la posición y el tamaño de las ventanas compatibles del escritorio visible de la **pantalla principal de macOS**, incluidas las flotantes. También guarda la rejilla, el orden de las pestañas de cada grupo de AMSpace y cuál queda al frente. La ubicación del puntero o de Ajustes no cambia la pantalla elegida.

Los avisos de permisos y otros paneles auxiliares de macOS no forman parte de la escena ni se mueven o minimizan al cargarla. Si una versión anterior guardó uno, AMSpace lo ignora sin que tengas que volver a guardar la escena.

Para cargar una escena, pulsa la letra de su tarjeta o haz clic en el selector; también puedes seleccionar **Cargar** en **Gestionar escenas…** o asignarle un atajo global desde **Atajo de escena…**. Siempre se pide confirmación antes de cambiar la distribución.

Al confirmar, AMSpace reutiliza ventanas de la misma aplicación aunque el título o el contenido hayan cambiado. Solo utiliza las de la principal y su escritorio visible; no importa ventanas de la secundaria para completar puestos. Si faltan ventanas, intenta prepararlas sin cambiar de escritorio. Las sobrantes de la principal pueden minimizarse, nunca cerrarse.

La distribución se aplica en la principal actual, no en el escritorio original. Un cambio de pantalla principal o de escritorio puede invalidar la operación: vuelve a revisar antes de cargar.

Si no se pueden completar los puestos de forma segura, AMSpace avisa. Las apps preparadas pueden quedar abiertas. Se guarda el orden y la pestaña activa de los apilamientos de **AMSpace**, no las pestañas internas de las apps, documentos o contenido de las ventanas.

Recolocar las ventanas de una cuadrícula ajustada conserva sus huecos y proporciones; intercambia o reordena qué ventana ocupa cada hueco. Redimensionar desde una esquina exterior ajusta la división interna opuesta manteniendo el límite de pantalla, incluido el caso de una ventana izquierda y dos apiladas a la derecha.


Al cambiar de Space, el gestor conserva el mosaico y pausa las consultas y escrituras de geometría durante 400 ms desde el último aviso. Después busca muestras estables en una ráfaga limitada y vuelve a comprobar la pertenencia antes de colocar. Al volver a un escritorio, una ventana minimizada que ya salió del mosaico solo recupera su hueco al reaparecer. Si la ventana visible ya tiene el tamaño y la posición previstos, el gestor evita animarla desde un tamaño anterior comunicado por la aplicación.

Al trasladar una ventana a otro Space, elimina su hoja del origen solo cuando macOS confirma la llegada. Si no cabe en el mosaico de destino, la envía como flotante sin redimensionar el resto y muestra un aviso. Puedes devolverla al mosaico cuando haya espacio. Las lecturas transitoriamente incompletas no equivalen a ventanas cerradas.


En Espiral, las ventanas nuevas continúan el giro de la última división, aunque otra ventana tenga el foco. Se conservan los tamaños ajustados y el sentido del giro después de cerrar ventanas. La aplicación no sustituye automáticamente Espiral por Cuadrícula: si no caben los mínimos, muestra un aviso. Puedes reconstruir la forma inicial volviendo a elegir **Espiral** en el selector de plantilla.

En **Barra de menús**, elige **Sin color** para dejar transparente el fondo del widget. El fondo es independiente del borde; se respetan tanto las preferencias de la paleta anterior como los colores personalizados. Se dibuja con una capa nativa estática, sin temporizadores.

Todas las plantillas permiten ajustar las divisiones compartidas arrastrando bordes y esquinas. Las posiciones conservan los tamaños ajustados cuando intercambias las ventanas. En Centrada, Centrada XL y Principal vertical, las divisiones que delimitan a la principal se mueven simétricamente para mantenerla en el centro. Se respetan los mínimos de las aplicaciones y, si está activada, la rejilla de ajuste.

## Atajos globales y traslado de ventanas (0.7)

La sección **Atajos** reúne las combinaciones del selector, ventana flotante, cambio de escritorio y traslado de ventanas. Los atajos nuevos de navegación se activan con su propio interruptor; están desactivados inicialmente. Se conservan los atajos anteriores de Mosaico.

| Acción | Combinación inicial |
|---|---|
| Ir al escritorio 1–9 de la pantalla principal, desde cualquier pantalla | ⌘1–9 |
| Enviar la ventana al escritorio 1–9 de su pantalla | ⌃⌘1–9 |
| Enviar a la pantalla izquierda | ⌃⌘⌥← |
| Enviar a la pantalla derecha | ⌃⌘⌥→ |
| Alternar flotante/mosaico | Se conserva la combinación existente; inicialmente ⌃⌥T |
| Selector de plantillas | Se conserva la combinación existente; inicialmente ⌃⌥Espacio |

Los atajos de izquierda y derecha se guían por los bordes de las pantallas. Una pantalla situada justo encima o debajo queda fuera de ese recorrido. AMSpace da preferencia al monitor lateral que comparte altura con el de origen. Se detiene en el extremo y evita enviar ventanas a una pantalla ocupada por una aplicación a pantalla completa.

Cada pulsación consulta el orden actual de Mission Control. Si macOS devuelve un orden incompleto o ambiguo, el envío se cancela para proteger el destino. Al cambiar de monitor, AMSpace espera a que Accesibilidad y WindowServer coincidan en la nueva posición antes de confirmar la llegada.

Si envías una ventana fuera de Mosaico a una pantalla más estrecha y la devuelves con el atajo inverso, recupera su tamaño y posición originales siempre que cupiera en el área de trabajo. AMSpace solo recuerda el último traslado confirmado en esta sesión. Si mueves o redimensionas la ventana en destino, respeta ese cambio. También comprueba que sigan siendo los mismos escritorios y áreas de trabajo.

Al volver a abrir AMSpace, Mosaico reconoce el orden y las divisiones de las ventanas independientes que ya encajan en la plantilla del escritorio. Para recuperar un conjunto concreto de aplicaciones y grupos, guarda una escena de trabajo.

Los atajos de cambio de escritorio controlan siempre la **pantalla principal**, aunque el foco o el puntero estén en otra. El indicador y sus clics siguen correspondiendo a la pantalla del puntero. Los atajos de envío conservan como origen la pantalla de la ventana activa.

**Dar prioridad a los atajos de AMSpace**, desactivado inicialmente, filtra únicamente las combinaciones configuradas antes de que lleguen a las aplicaciones. El estado indica si está activo, suspendido o si se han usado reservas normales como alternativa. No garantiza prioridad absoluta frente a macOS, entrada segura ni otros interceptores. No se registran textos ni historial del teclado. Las combinaciones duplicadas dentro de AMSpace se rechazan conservando los ajustes previos; las reservas normales muestran cuántas combinaciones no están disponibles.

**Transición opcional en macOS 27.3 y posteriores.** Al pie de Ajustes, junto a Accesibilidad, puedes ver si AMSpace tiene permiso de Grabación de pantalla y solicitarlo. Es opcional. Para usarlo, activa **Ajustes → Atajos → Ocultar el recorrido entre escritorios**. Mantén marcada la vuelta al origen para seguir allí. Con **Permiso…** puedes revisar la autorización. Si macOS pide reiniciar AMSpace, vuelve a abrirla desde Aplicaciones.

**Envío sin ratón en macOS 27.3 y posteriores.** Pulsa tu atajo con una ventana normal activa. Puedes mover el puntero durante el envío. AMSpace no pulsa botones, no mueve el cursor ni necesita una zona libre de la barra de título. Mantén activada **Volver al escritorio de origen después de enviar la ventana** para quedarte donde estabas.

- Si AMSpace confirma que la aplicación tiene una sola ventana y no detecta una asignación previa, puede enviarla directamente mientras sigues en tu escritorio. Este envío no captura la pantalla. El mosaico de destino se ajusta al entrar.
- Con varias ventanas, en caso de duda o si prefieres seguir a la ventana, el Dock lleva la ventana seleccionada. Si está activo el atajo de Mission Control para el escritorio de destino con ⌘ o ⌃ y su número, puede ir directamente. En su defecto se necesitan Control + flecha en la dirección del envío y el puntero en la pantalla de la ventana. AMSpace no cambia esos ajustes. La ruta debe pasar por escritorios normales.

Durante la transición del Dock, espera a que termine el cambio para hacer clic o escribir. El escritorio activo cambia de verdad y una interrupción puede dejarte en otro escritorio. Con la opción de ocultar el recorrido activada, se muestra una imagen temporal de la pantalla sin la ventana elegida. Se descarta al terminar, sin escribirla en disco ni enviarla a servicios externos. La transición respeta Reducir movimiento. Sin permiso o si la captura no llega a tiempo, verás los cambios de escritorio.

En versiones anteriores, **Al enviar a otro escritorio, permanecer en el origen** está activado inicialmente. Desmárcalo para seguir a la ventana, después de que macOS confirme su traslado. La operación comprueba identidad, tipo de ventana, ubicación y disponibilidad del destino. Se rechazan ventanas fijadas a varios escritorios, diálogos, pantalla completa y entrada segura. Los traslados tienen un plazo acotado, sin reenvíos repetidos entre Spaces. La llegada se confirma antes de confirmar el modelo del mosaico; un fallo deja el modelo sin esa propuesta y la reconciliación normal comprueba el estado real.

El origen libera el hueco tras confirmar la llegada. El destino conserva su plantilla, rejilla, proporciones y ventanas existentes; se valida una copia antes de pedir el traslado. Con el puente anterior se intenta colocar el mosaico oculto antes de completar el traslado, sin activarlo. Las aplicaciones que rechacen esa colocación se reconcilian al entrar. Las flotantes siguen siendo flotantes. El envío silencioso depende de que macOS acepte el puente nativo; si no está disponible, se indica en Atajos. No necesita desactivar SIP ni inyectar código.

El cambio de escritorio conserva el mecanismo nativo por saltos, también para los atajos. Saltar de 1 a 3 puede recorrer el 2; no se utiliza una selección que solo cambie el número reportado sin cambiar la presentación real.

## Plantillas personalizadas (0.8)

[Última publicación y notas](https://github.com/amartinrojarvis/amspace/releases/latest).

La versión 0.8.0 añade **Mosaico → Rejilla y plantillas**: escribe un nombre y pulsa **Guardar actual** para conservar las divisiones y proporciones de esa pantalla. Elige una plantilla para ver su preview y aplicarla a otro escritorio con el mismo número de ventanas en mosaico. Las aplicaciones no se abren automáticamente; se conserva la rejilla del destino. Puedes eliminar diseños sin modificar el mosaico aplicado. La copia rápida por escritorio sigue disponible.

La versión 0.8.1 extiende el selector de ⌃⌥Espacio a esas plantillas guardadas: cada una ocupa una tarjeta con su nombre y su miniatura, se previsualiza con las ventanas reales y se aplica con Intro o clic. Solo se habilitan las que tienen el mismo número de huecos que el mosaico de esa pantalla y caben en su área útil.

En 0.8.2, el indicador y los atajos ⌘1–9 pasaron a seguir la numeración del monitor que contiene el puntero. Ahora solo el indicador conserva ese criterio: los atajos de navegación controlan la principal desde cualquier pantalla. Las versiones 0.8.3, 0.8.4 y 0.8.5 dejan el mosaico asentado con una única escritura por ventana al volver a un escritorio: cada ventana conserva su hueco desde el primer escaneo, sin el doble ajuste visible anterior. 0.8.6 baja el temporizador a 0,25 s en reposo con una sola lista del compositor por cuadro; 0.8.7 cubre también las listas transitorias con hueco en el medio o id extra provisional tras varios gestos; 0.8.8 comparte una única lectura nativa de pertenencia por cuadro, acota la ráfaga de lecturas incompletas y hace converger el mínimo aprendido, y 0.8.9 extiende ese memo al grupo de pestañas nativa.

La versión 0.9.0 hace conmutable el lote interpolado del mosaico (**Animar colocaciones**, `tile.animate`: con 0 queda una única escritura por ventana y el temporizador de reparación), dibuja el marco de reelección con esquinas suavemente redondeadas sobre el `visibleFrame` para que se vean sus cuatro lados bajo la barra de menús (**Borde al reelegir el escritorio**, `flash`) y suma los paneles de servicio del sistema —progreso de copia, Abrir/Guardar y Vista de Safari— a las aplicaciones flotantes permanentes, que conservan su propia geometría.

La versión 0.9.1 también dibuja ese marco cuando el traslado de una ventana no cambia de destino (la ventana ya estaba en ese escritorio), de modo que la ausencia de deslizamiento nativo sigue teniendo confirmación visible. Las demás incidencias de traslado muestran solo su texto.

La versión 0.9.2 acorta los plazos fijos que marcan la latencia visible, sin añadir sondeos: la verificación de una escritura final y su único reintento pasan a 60 ms, la barrera de reentrada admite dos muestras coincidentes durante 60 ms, la pausa tras el aviso de escritorio baja a 400 ms y con ella la del borde, y el asentamiento por salto y el reintento de colocación oculta quedan en 120 ms. El ritmo del temporizador no cambia (1/60 s con movimiento, 80 ms con verificación o asentamiento en vuelo, 250 ms en reposo).

La versión también protege los diseños editados al cambiar de Space en otro monitor y cuando una app tarda en responder a AX. Cuando no se ha configurado otro modificador, el envío usa **⌃⌘1–9**; el grupo debe estar activado en Atajos. General incluye **Copiar diagnóstico** de la instancia abierta. El estado de las comprobaciones físicas está en [VALIDATION.md](docs/VALIDATION.md).

La versión 0.9.3 añade los **grupos de pestañas del mosaico**: al soltar en el tercio superior de un hueco, la ventana arrastrada pasa a ese hueco como una pestaña más y las dos comparten un único hueco del árbol, sin dividir la pantalla ni perder las proporciones ajustadas. El interruptor **Agrupar como pestañas** (Mosaico, clave `tile.groups`, ausente = 1) activa o desactiva esa intención para los gestos siguientes. Cerrar la pestaña visible promueve a su hermana en el mismo rectángulo, y seleccionar una pestaña nativa sigue reutilizando la hoja ya existente.

La versión 0.9.4 dibuja esas tiras y los iconos de intención. Cada grupo muestra su tarjeta con el icono y el título de cada pestaña, con la activa resaltada, y el destino del arrastre se anuncia con un símbolo del sistema: apilado o intercambio.

La versión 0.9.5 refresca la línea de permiso de Accesibilidad en cada cuadro del temporizador de la ventana de Ajustes, de modo que el círculo se pone lleno nada más conceder el permiso en Preferencias del Sistema, sin tocar ningún control.

La versión 0.9.6 añadió comprobaciones de objetos ausentes en Sparkle, pero no resolvió correctamente la propiedad del icono. La 0.9.7 retiene el resultado prestado de `icon` y convierte `AXTitle` mientras su objeto sigue vivo; añade selección desde la tira y corrige la geometría compartida y las transiciones del modelo de grupos. La validación y sus límites se registran en [VALIDATION.md](docs/VALIDATION.md). Se publica por autorización del usuario; falta completar la comprobación nativa AX.
