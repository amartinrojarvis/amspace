# Arquitectura

Para comenzar a contribuir: [guía de agentes](../AGENTS.md), [desarrollo y diagnóstico](DEVELOPMENT.md) y [contratos nativos y regresiones](NATIVE_INVARIANTS.md).

```text
NSStatusItem ─── clic izquierdo ─── cambio de escritorio
             └─ clic derecho ───── NSPanel de ajustes
     │                        │
     ├── NSWorkspace ── Spaces (SkyLight, lectura)
     │                        │
     ├── WindowServer ─ ID de ventana ─── panel de borde
     │                        │
     └── NSTimer opcional ── cursor quieto ── AX hit-test + foco
                              │
                         NSUserDefaults
```

## Módulos

| Módulo | Responsabilidad |
|---|---|
| `focus.rs` | Activación del teclado por ID de ventana, separada de AXRaise; protocolo documentado por yabai (MIT) |
| `space_switch.rs` | Cambio directo asíncrono mediante gestos nativos de escritorio |
| `space_style.rs` | Texto atribuido y SF Symbols; color activo/inactivo y preferencias por ID de escritorio |
| `model.rs` | Presentación del indicador y normalización de preferencias |
| `spaces.rs` | Resolución opcional de SkyLight; indicador por puntero/Space activo, navegación por teclado en la principal y envíos por pantalla de origen |
| `accessibility.rs` | RAII de CoreFoundation, consultas AX, observador de foco y ciclo de vida, respaldo de geometría |
| `window_server.rs` | Identidad, orden, geometría y radios reales; notificaciones de movimiento, tamaño, creación y cierre |
| `native.rs` | Puente AppKit pequeño: vistas, texto y colores |
| `updater.rs` | Puente Rust a Sparkle, ciclo de actualización y búsqueda opcional |
| `ui.rs` | Ciclo de vida, ajustes, panel de borde, temporizador e ítems de inicio |
| `i18n.rs`, `i18n/*.rs` | Idioma inmutable del proceso y catálogos estáticos de interfaz; sin sondeo ni traducción de datos del usuario |
| `tiling.rs`, `tile_manager.rs` | Modelo de ocho plantillas y coordinación por pantalla/Space, gestos, mínimos, animación y restauración |
| `custom_templates.rs` | Biblioteca de plantillas con nombre, validación y persistencia por UUID |
| `tile_mouse.rs`, `tile_picker.rs`, `layout_thumbnail.rs`, `tile_rules.rs` | Intención de arrastre, selector, miniaturas y reglas de flotantes |
| `shortcuts.rs`, `tile_hotkey.rs` | Configuración transaccional, Carbon y tap prioritario |
| `window_move.rs`, `sky_bridge.rs` | Preparación, envío y confirmación de traslados nativos opcionales |
| `desktop_preview.rs`, `desktop_mode.rs` | Preview de geometría real y pausas por presentación del escritorio |
| `border.rs`, `bar_background.rs`, `instance.rs` | Dibujo del panel/fondo y exclusión de instancias |

## Idioma y recursos nativos

`main` inicializa el idioma antes de construir AppKit y Sparkle. `app.language` elige Sistema, Español o English para el próximo arranque. Sistema respeta el primer idioma compatible de macOS y usa inglés si no hay ninguno. El dominio volátil `NSArgumentDomain` recibe `AppleLanguages` solo para este proceso; sus otras claves se conservan y no se modifica la lista global ni persistente.

Los textos propios se traducen explícitamente en su punto de consumo mediante catálogos `match` y formatos literales bilingües. No se traduce la entrada de helpers genéricos: títulos, nombres de aplicaciones y plantillas personales son datos. Idioma e índices de presentación nunca cambian IDs de layout, teclas, modificadores ni valores guardados. No hay red, sondeo, carga de catálogos por cuadro ni asignación adicional para obtener una traducción estática.

## Geometría de Ajustes

El panel no activador de Ajustes usa puntos nativos, con un tamaño preferido de 940 × 744 y un mínimo de 700 × 568. Al volver a abrirlo se recalcula el área útil de la pantalla del puntero. Si cambia el tamaño necesario se conserva el NSPanel y la sección seleccionada. La jerarquía anterior se retiene hasta renovar las referencias prestadas y se descartan avisos de barras laterales antiguas. Si solo cambia la posición, se corrige el origen para mantener los controles en pantalla.

El menú «Ir a…» comparte la navegación de la barra lateral y busca cada control en su propia página. Sus identificadores de interfaz son independientes de las preferencias. Las páginas usan desplazamiento nativo y alineación superior. En Barra de menús se desplaza solo la lista de escritorios. La muestra del borde utiliza formas de AppKit y se actualiza al cambiar el grosor o el color, sin capturar el escritorio ni consultar AX. Las miniaturas usan colores dinámicos de AppKit que se adaptan al aspecto claro u oscuro.

## Seguridad de memoria y ciclo de vida

Todos los objetos de AppKit y las referencias AX se usan en el hilo principal. El tap de atajos utiliza un hilo propio únicamente para eventos y su run loop CF; encola las acciones de ventanas al hilo principal. Los objetos Objective-C propietarios usan `Retained`; AppKit retiene sus subvistas. Los punteros no propietarios a controles solo se usan mientras existe su ventana. Los resultados `Create` y `Copy` de CoreFoundation usan `Owned` y liberan su referencia en `Drop`.

Los callbacks de una sola ejecución que completan asentamiento, traslado, foco, reanudación de presentación o retirada de overlays usan `with_app_deferred`. Si AX reentra mientras `APP` está prestada, se reprograma el mismo selector a 10 ms en `NSRunLoopCommonModes`; se cancela su copia anterior para mantener una única entrega pendiente. No se crea un temporizador recurrente. El diagnóstico de `ui_diagnostics.rs` fuerza esa reentrada con paneles y preferencias propios.

Los límites de ratón se guardan fuera de `APP` en una cola FIFO de ocho entradas, con caducidad de 350 ms y una única entrega diferida reemplazable si AX reentra. Antes de encolar un down se captura `Grab` (PID, ID y bounds de WindowServer): identificar la ventana o medir su inicio al entregar pierde el origen si ya se movió. La cola conserva esa captura y el punto de cada soltado. Un único campo separado agrupa el último movimiento recibido mientras se entrega la pulsación. Cada nueva frontera lo descarta. `native_captured` conserva la espera del mouse-up incluso con la zona flotante desactivada; el reloj cancela al caducar o cambiar de contexto. Desbordar o reconfigurar descarta las entradas antiguas. Las fronteras nativas solo capturan/finalizan la intención: la reconciliación y colocación completas quedan para el siguiente ciclo del reloj existente, una vez drenada la cola.

Mosaico instala en el hilo principal un único observador Quartz de sesión anotada en modo pasivo, al final de la cadena. Solo solicita los tipos 1, 6 y 2, sin movimientos en reposo ni teclado. Si no puede instalarlo usa un monitor global de AppKit con la misma máscara. Nunca están ambos activos. Al pausar se retira la fuente y se invalida el puerto. Una interrupción cancela la secuencia y solo un timeout permite rehabilitar el puerto.

Los avisos de geometría del ID capturado permiten consultar el cursor si el botón sigue pulsado y falta una muestra de movimiento. El plazo existente de 120 ms también recupera la posición si deja de responder el reloj visual. La recuperación no inicia gestos ni confirma destinos. Tras detectar un redimensionado se evita realimentar las escrituras propias. No se crea un reloj en reposo.

Los eventos se entregan de forma asíncrona. `Grab::from_event` usa el ID y PID de `CGEvent` en vez de buscar de nuevo en el punto antiguo; un destinatario conocido que ya desapareció no se sustituye por otro. Para reconocer un movimiento que terminó antes del callback, `Manager::observed_frames` conserva geometría AX observada al confirmar una colocación o al reconciliar en reposo. Solo se reutiliza con PID, Workspace y área vigentes, sin transición/verificación y con la pulsación dentro del marco previo. Ni `Managed::original` ni el destino optimista de `applied` constituyen esa evidencia. El caché se retira al olvidar/restaurar ventanas, iniciar colocaciones o cambiar de Space; reutiliza el reloj existente.


Las notificaciones AX y del compositor comparten la cola de `window_server.rs`: su máscara pendiente vive fuera de `APP`, se combina sin asignaciones y solo existe una entrega encolada. Si la UI está prestada se conservan los indicadores y se reintenta a 10 ms, sin bucle activo. Las notificaciones recibidas durante una entrega tampoco se pierden. Se elimina el selector y el indicador redundante de actualización AX que antes podían quedar pendientes o perder el evento.

La entrega de presentación conserva la notificación si AX tiene prestada la UI y descarta un modo obsoleto antes de reintentar. El mosaico conserva por separado el inventario tomado al detectar «Mostrar escritorio»: si la salida adelanta la entrega de entrada, se aplican ambas transiciones al modelo sin reiniciar relojes obsoletos. No añade sondeo en estado normal.

El observador AX se elimina del run loop antes de liberarse o cambiar de ventana. Los temporizadores se invalidan al desactivar el foco o suspender la sesión. Los callbacks AX agrupan notificaciones en el siguiente turno del run loop, sin temporizador de 16 ms, para no modificar el observador mientras se ejecuta su callback. Los callbacks del compositor usan un ID atómico para mover el panel sin pasar por AppKit; los cambios de tamaño y foco se entregan al hilo principal mediante dispatch. La suscripción incluye todas las ventanas visibles de la app activa y eventos globales de creación/cierre, incluso cuando todavía no existe una ventana seleccionada. `try_borrow_mut` evita reentrancia de la UI durante llamadas a AppKit.

Las referencias a símbolos privados se resuelven una sola vez y el framework permanece cargado. Se comprueban los tipos de CFDictionary, CFArray, CFNumber y AXValue antes de leer datos. Los símbolos ausentes producen un estado explícito no disponible.

## Coordenadas y borde

WindowServer devuelve coordenadas globales con origen superior izquierdo de la pantalla principal. AppKit utiliza el origen inferior izquierdo de esa misma pantalla. El panel convierte `y = altura_principal - y_windowserver - altura_ventana`, sin margen exterior. El trazo se pinta hacia dentro del rectángulo real. El radio se consulta por ventana y se aplica con curva continua de Core Animation; si el metadato no está disponible se usa un radio de respaldo de 10 puntos.

El panel usa `NSWindowCollectionBehaviorTransient`: macOS lo oculta en Mission Control, en lugar de mantenerlo inmóvil como un panel `Stationary`. Es transparente, no activable e ignora eventos del ratón. Está en nivel flotante y se muestra sin ordenarse respecto a ninguna ventana ajena. Una máscara Core Animation conserva únicamente la región del objetivo que no cubren otras ventanas. El recorte usa resta secuencial de rectángulos disjuntos y descarta oclusores totalmente transparentes. Los cambios de orden solo actualizan esa máscara: nunca activan ni elevan al propietario del borde.

El panel usa la geometría del objetivo y su máscara de una misma lista de WindowServer. Si falta el objetivo, falla la consulta o no queda región visible, se oculta el panel sin reutilizar la máscara anterior. El recorte subdivide las regiones en el mismo vector: una ventana que no las toca no obliga a copiarlas.

Un marco totalmente visible no necesita máscara. Si el marco anterior también estaba despejado, moverlo no vuelve a vaciar la máscara ni fuerza por sí solo un `flush` de Core Animation; pasar de cobertura parcial a total visibilidad sí retira la máscara anterior.

El movimiento adelanta la traslación del panel propio mediante `SLSMoveWindow`; el siguiente turno del hilo principal actualiza la máscara de oclusión si cambió. No se capturan texturas ni se dibuja una copia del contenido ajeno. Redimensionar actualiza el panel y su capa sin animaciones implícitas y fuerza el commit de Core Animation. Creación y activación ejecutan además una reconciliación a los 80 ms, porque una app puede activarse antes de ordenar su primera ventana. No hay sondeo permanente del borde.

No se modifica ni se inyecta código en la ventana objetivo. Es un overlay externo; no puede ofrecer una garantía de composición atómica con cualquier aplicación o animación del sistema.
El marco de reelección (`border::Flash`) comparte nivel y comportamiento de colección con el borde: panel propio no activable, sin sombra, con su capa `borderColor` fija, `cornerRadius` de 8 pt y rect igual al `visibleFrame` de la pantalla, de modo que el trazo superior no queda oculto tras la barra de menús. Su vida es un `Instant` acotado; la entrada y la salida se programan con dos `performSelector:afterDelay:` que se cancelan y reemplazan, de modo que el cuadro nunca se reinicia dentro de la misma ventana. No tiene temporizador propio ni interviene en el escaneo del mosaico.

## Foco y permisos

El temporizador se registra con la constante exportada NSRunLoopCommonModes de Foundation. Solo existe con foco habilitado y permiso AX vigente. Consulta cursor, botones y modificadores; descarta arrastre y ⌥, exige 240 ms de reposo y dispone de tres intentos acotados por posición. AX corrobora la ventana y excluye menús, superficies auxiliares y diálogos protegidos; un subrol ausente o no estándar no descarta una ventana normal confirmada por WindowServer. WindowServer identifica la ventana visible exacta. Esto evita tanto un AX hit-test obsoleto entre ventanas hermanas como la capa transparente de pantalla completa que publica Dock.

Al completar el presupuesto de una posición, deja de consultar el cursor: retira ese temporizador y espera movimiento o soltado en los monitores pasivos local y global de AppKit. El primer aviso programa la reanudación en el hilo principal; una ráfaga no genera un callback pendiente por muestra. Durante movimiento continuo sigue limitado al ritmo anterior. Si no consigue instalar ambos monitores conserva el temporizador existente. Un cambio de Space también rearma la observación; el teclado no la dispara.

La activación utiliza GetProcessForPID, _SLPSSetFrontProcessWithOptions y registros de activación por ID de ventana. El formato está adaptado de yabai (MIT; licencia incluida). Entre ventanas del mismo proceso se separan desactivación y activación por 40 ms mediante un selector diferido, sin bloquear el hilo principal. La operación se cancela si el cursor se mueve, se pulsa un botón, se mantiene ⌥ o se desactiva la función antes de completarse. AXRaise solo se ejecuta si el usuario activa Traer al primer plano. No se inyecta código ni se sintetiza un clic de ratón.

El foco automático conserva el vídeo en primer plano: no busca destino en un Space no ordinario bajo el cursor, y no activa ni desactiva ventanas si AX indica pantalla completa o si una superficie visible de la app frontal ocupa el marco físico de una pantalla. La geometría cubre reproductores sin `AXFullScreen` y no confunde una ventana maximizada dentro del área útil. Se usa también al entregar la petición diferida, en la misma consulta de WindowServer que el hit-test. Un cambio de Space cancela la petición anterior y reutiliza la pausa de 400 ms; no añade temporizador ni cambia el foco por clic explícito.

El objetivo de foco se conserva para que el borde siga la ventana que recibe el teclado aunque no sea la primera en la pila. Se descarta al pulsar el ratón, cambiar de proceso o detectarse otro foco AX después del periodo de asentamiento. El borde adapta su máscara a las ventanas oclusoras, sin ordenar ventanas ajenas.

La decisión de activar compara el PID frontal y el ID que devuelve el foco AX en ese momento; el objetivo conservado para el borde no sustituye esa lectura. El presupuesto de la posición se completa solo si la ventana ya tenía el foco o tras confirmarlo. Desactivar o reconfigurar el foco cancela el selector y la petición pendientes; no se reinicia el presupuesto por cada cambio de foco nativo, pues eso robaría de nuevo el teclado bajo un cursor inmóvil.

Sueño y despertar usan la misma entrega diferida que las otras transiciones. Dormir cancela `Switch` y `PendingTransfer`; despertar no recupera sus planes antiguos. Iniciar un cambio de escritorio descarta el selector de plantillas abierto. El indicador y la apertura del selector no compiten con un traslado en curso; los cambios de configuración de Mosaico se rechazan durante ese traslado y restauran el valor visible del control. Una petición nativa ya enviada puede completarse: cancelar el coordinador no la revierte ni confirma un modelo optimista.

La app no concede permisos por sí misma. El botón Accesibilidad solicita el diálogo del sistema y abre su panel. `App` conserva el último resultado de `AXIsProcessTrusted`: una transición reconfigura Borde, Foco y Mosaico según sus preferencias y la pausa vigente. Al concederlo, el primer `tileTick:` se entrega en el siguiente turno del hilo principal, sin esperar una notificación de ventana. Desactivar o reconfigurar cancela ese tick pendiente.

Durante la solicitud o un inicio sin autorización con alguna función habilitada, `permissionTick:` comprueba el permiso cada 100 ms durante un máximo de cinco minutos; no es un sondeo permanente. Concederlo, dormir o terminar cancela el seguimiento. El aviso distribuido no documentado `com.apple.accessibility.api` es solo una invalidación opcional, entregada incluso en segundo plano: se ignora su payload y se consulta de nuevo el permiso real. La reentrada AX difiere un único callback en modos comunes en vez de perderlo. Volver a la app sigue comprobando la autorización.

Los errores del registro de inicio de sesión se muestran y se consulta el estado real de `SMAppService` para no dejar un interruptor engañoso.

## Apilado desde el indicador

`ui_stack.rs` guarda la selección en el menú temporal de AppKit. La propuesta vive fuera del préstamo de la app hasta que se cierra el menú. `tile_manager/stack_menu.rs` comprueba foco AX, PID e ID de ambos extremos, escritorio, área, distribución y elegibilidad. El destino es el miembro visible de otro hueco. Se reutilizan la propuesta de agrupación, Deshacer y la cola de colocación del arrastre. No hay observadores adicionales.

## Actividad en segundo plano

`ui_activity.rs` reutiliza la suscripción de Mosaico a `AXWindowCreated`. Si solo se activa esta función se instala la suscripción por aplicación sin observar la geometría. El callback conserva el elemento en una cola fija del hilo principal. La resolución se difiere a la entrega de WindowServer. El aviso de lanzamiento permite recuperar una primera ventana única anterior al observador. Se deduplican PID e ID y se limita la cola a 32 entradas con tres reintentos de lectura y caducidad de 1,2 s. No hay reloj en reposo.

La opción `--open-from` de `quiet_open.rs` envía una pista por datagrama local sin bloqueo antes de delegar la apertura en macOS. El canal reside en el directorio temporal privado del usuario y no admite rutas ni órdenes de apertura. El receptor solo lee durante una creación real. Descarta pistas futuras, anteriores a tres segundos, duplicadas o sin correspondencia entre bundle receptor y escritorio de origen revalidado. Una pista no interrumpe la apertura ni obliga al agente a esperar confirmación.

Las reglas asocian el identificador de bundle receptor al UUID de un escritorio normal. «Nunca mover» y las reglas obsoletas bloquean la inferencia. Si coinciden varias pistas o cambió el escritorio de origen, se descarta la inferencia para esa creación. Se usa la misma captura de WindowServer para comprobar origen y receptor. Sin regla ni pista se exige un origen único de la aplicación en segundo plano o del padre directo de un proceso recién iniciado. Un escritorio visible, una transición o un gesto activo impiden un envío automático.

`Destination::Background` recibe un ID nativo. Reutiliza el plan de teclado y la confirmación de llegada, sin consultar la ventana activa como candidata ni seguir el envío. El indicador utiliza el ID de Space. La miniatura compara PID e ID al dibujar el contorno. Las marcas son efímeras.

## Referencias técnicas

- [Apple: NSWorkspace.activeSpaceDidChangeNotification](https://developer.apple.com/documentation/appkit/nsworkspace/activespacedidchangenotification).
- [Apple: AXObserverCreate](https://developer.apple.com/documentation/applicationservices/1460133-axobservercreate).
- [Apple: SMAppService](https://developer.apple.com/documentation/servicemanagement/smappservice).
- [objc2: interfaz con Objective-C](https://docs.rs/objc2/latest/objc2/).
- [JankyBorders: declaraciones de SkyLight y notificaciones de WindowServer](https://github.com/FelixKratz/JankyBorders/blob/main/src/misc/extern.h).
- [Hammerspoon: investigación e integración de SkyLight/Spaces](https://github.com/Hammerspoon/hammerspoon/blob/master/extensions/spaces/libspaces.m).

Las cabeceras del SDK de macOS son la referencia para los selectores, las firmas C y las constantes AppKit. La implementación Rust es propia; las firmas y los IDs de eventos privados se contrastan con proyectos que documentan el comportamiento de WindowServer.

## Actualizaciones

El bundle incorpora Sparkle 2.10.1, cargado mediante NSBundle desde Contents/Frameworks. Todos sus objetos permanecen en el hilo principal. SPUStandardUpdaterController ofrece los diálogos nativos y SPUUpdater persiste la preferencia de búsqueda. Se verifica la firma Ed25519 del feed y la del ZIP antes de extraerlo. No se envía perfil del sistema y las instalaciones automáticas están deshabilitadas. El modo cargo run funciona sin el framework, con los controles de actualización deshabilitados.

El empaquetador fija versión y SHA-256 de Sparkle. El script prepare-release.py comprueba coherencia de versiones, firma ZIP y feed con la clave del Llavero y genera sumas SHA-256. El feed público se actualiza después de publicar el archivo, evitando anunciar una descarga inexistente.

## Estilos de escritorio

Snapshot incluye IDs y el índice activo de la pantalla actual. space_style construye una cadena atribuida con NSColor semántico, opacidad 1/0,38 y SF Symbols nativos. No hay redibujado periódico. Los cambios de escritorio/app/pantalla y las preferencias refrescan el indicador. Los iconos se guardan por ManagedSpaceID en NSUserDefaults; el panel reconstruye sus filas al cambiar la lista de escritorios y admite desplazamiento. Las preferencias desconocidas se normalizan a números legibles.

## Instancia única

Un bloqueo advisory flock en Application Support permanece abierto durante la vida del proceso. Una segunda apertura sale sin crear otro indicador ni otro temporizador. El descriptor se libera al terminar; la comprobación de diagnóstico puede ejecutarse simultáneamente. La carpeta no contiene contenidos de ventanas ni datos de actividad.

## Cambio de escritorio

El `NSStatusItem` usa un único `NSStatusBarButton` para recibir clics físicos. Sus segmentos de 24 pt dibujan cada escritorio y conservan acciones AX individuales, pero su `hitTest` devuelve `nil` para que el botón gestione el ratón. El clic izquierdo utiliza la posición del cursor convertida a las coordenadas del botón: el evento reenviado por el anfitrión puede indicar el centro del grupo. El clic derecho y Control-clic abren el menú de acciones: guardan la posición real de la pulsación y anclan el menú en coordenadas globales, justo fuera de la barra de esa pantalla. El marco lógico del botón no siempre corresponde al que muestra el anfitrión. Los segmentos se conservan cuando solo cambia el estado activo. Con más de nueve escritorios, un menú nativo mantiene disponibles todos los destinos sin ensanchar la barra. Ningún menú entra en seguimiento con el préstamo de `App` abierto.

La selección vuelve a consultar la pantalla, el ID y la posición real del destino, incluyendo las posiciones de espacios a pantalla completa. Se resuelve CGDisplayID a partir del UUID de pantalla. `space_switch` envía una secuencia nativa de gesto horizontal sin abrir Mission Control. macOS 27 exige un payload IOHID serializado y orientado según la preferencia de desplazamiento natural. El protocolo está adaptado de [iss](https://github.com/joshuarli/iss) y [strafe](https://github.com/rileycx/strafe); se incluyen sus licencias. No hay interceptores globales de gestos.

Los atajos numéricos resuelven `CGMainDisplayID` y el orden de escritorios normales de esa pantalla en cada pulsación, sin depender del foco ni del puntero. La lectura comparte el iterador nativo con los envíos, pero no construye una lista ni textos del indicador para elegir un único destino. El indicador y sus clics siguen al puntero; los envíos siguen usando la pantalla de la ventana. La reelección dibuja el marco en la pantalla del destino confirmado, no en `NSScreen.mainScreen`, que sigue al foco.

Solo durante una petición hay un temporizador de 50 ms, registrado en los modos comunes del run loop. Cada salto debe confirmar su ID real antes del siguiente: dos segundos de plazo por salto y ocho para la operación completa, sin bloquear el hilo principal. Se concede un margen de 120 ms al asentarse cada salto. Un clic nuevo sustituye el destino pendiente, conservando el salto que ya está en curso. Un cambio inesperado de escritorio cancela la petición. La operación no modifica preferencias, atajos ni propiedades de SkyLight y no desactiva SIP. El borde y el foco automático se suspenden durante el cambio. Al terminar se libera el estado pendiente; no queda sondeo de escritorios en reposo.

Las selecciones se entregan mediante un temporizador de una sola ejecución en los modos comunes del run loop. Si una llamada AX reentra mientras App está prestada, la entrega se reintenta en lugar de perder el clic.


## Gestor de mosaico

`tiling.rs` contiene el árbol binario, las plantillas puras y la clasificación de los cuatro bordes y el centro. `tile_manager.rs` adapta ese modelo a AX y SkyLight. `tile_hotkey.rs` registra las combinaciones Carbon. Mosaico y Borde comparten el registro nativo de WindowServer, no su estado de habilitación; los observadores AX del mosaico son independientes del borde.

La pertenencia se valida con `SLSCopySpacesForWindows`, sin inferirla de coordenadas ni del escritorio enfocado. Solo se aceptan ventanas con un único Space conocido. Cada display visible aporta su Space no fullscreen y `NSScreen.visibleFrame`, convertido a coordenadas globales AX. Si los símbolos privados no están disponibles, no se mueven ventanas.

`ui_tiling.rs` distingue motor habilitado, entrega inmediata ya encolada y próximo plazo. El primer aviso despierta el run loop principal en modos comunes sin esperar al siguiente barrido; otros avisos no posponen ese turno. Un único `NSTimer` de un disparo recoge el primer vencimiento entre verificación, animación, transición y descubrimiento de respaldo. Sin trabajo ni lagunas de cobertura no queda reloj del mosaico. Pausa, suspensión y pérdida de permiso retiran las fuentes. Esto no suprime los controles nativos que preceden a una escritura.

El descubrimiento comparte `AXWindows` por PID dentro de cada pasada. Incorporar ventanas hermanas, recuperar referencias y detectar pestañas nativas reutiliza esa instantánea. Una fila sin ID no invalida las ventanas identificadas; solo una consulta completa permite usar la ausencia de un ID para inferir el cambio de pestaña o un cierre. Una consulta fallida es desconocida, no una lista vacía. Se suscriben las fuentes antes de pedir el primer inventario; la configuración no resuelve el puente de traslados si ningún atajo de envío lo usa.

Las ventanas conocidas agrupan minimización, pantalla completa, posición y tamaño en una petición de Accesibilidad. Al descubrir una ventana se incluyen también el subtipo y la modalidad. Si el proveedor no admite el lote o faltan valores, se consultan por separado los datos necesarios. Las comprobaciones de ventanas auxiliares y de escritura de posición y tamaño siguen siendo obligatorias para admitir una ventana nueva. Una referencia caducada permite recuperar el elemento por PID e ID en el inventario de la pasada. Un fallo de transporte interrumpe la lectura.

La activación de una aplicación conocida pide una revisión de ese PID. Los reintentos de admisión se reservan para avisos de ciclo de vida y filas nuevas. El inventario, la geometría, los grupos de pestañas y la verificación de destinos del mosaico comparten el estado de espera por PID. Con `kAXErrorCannotComplete` se aplazan las lecturas restantes de ese proceso y continúan las de los demás. La primera consulta solicita a AX un límite de 12 ms por llamada. El reloj existente permite dos reintentos tras 250 ms y 1 s desde cada fallo, con límites de 32 y 80 ms. Tras agotarlos, solo se vuelve a probar cuando corresponde otra revisión. Durante los dos segundos posteriores a un fallo con el límite de 80 ms, una revisión parcial motivada por otros procesos omite las consultas al PID bloqueado. Un aviso propio o un inventario completo permiten una lectura corta antes de agotar ese plazo. La espera no programa otro temporizador. La pausa, la recuperación y la retirada del par PID/ID cancelan la espera.

Los límites se aplican al elemento consultado y se restablecen a 80 ms en las referencias compartidas con la colocación. La duración real depende de macOS. El registro de observadores mantiene sus propios reintentos tras 1 y 2 s. Con un inventario AX parcial se puede retirar una suscripción obsoleta si el ID carece de marco y de orden visible confirmado y un inventario completo de WindowServer descarta ese par en todos los Spaces.

Con un proceso aplazado, la revisión del mosaico omite también la consulta de foco y de títulos. La tira puede conservar la etiqueta de una pestaña en su posición si coinciden ID e instancia de la aplicación. La lectura de títulos tiene un límite propio de 32 ms y un fallo de transporte aplaza el resto de títulos de ese PID en el lote. El fallo de un título por sí solo no suspende la colocación. La reentrada en un Space usa 12 ms por consulta en las tres primeras muestras, 32 en las tres siguientes y 80 después, dentro del plazo de transición existente.

Si durante la reentrada no se obtiene ningún escritorio utilizable, se conserva la distribución y se cancelan los gestos y las escrituras sin validar. La recuperación utiliza el plazo compartido de cobertura de 500 ms. Al volver los datos se solicitan nuevas muestras estables antes de colocar ventanas.

La admisión automática prueba primero el conjunto completo; si no cabe, conserva los huecos que siguen vigentes y prueba las llegadas sin bloquear el resto del escritorio. Una ventana independiente cuyo límite nativo aprendido impide todo el ajuste puede quedar fuera si retirarla basta para recuperar la distribución; no se disuelven grupos. Estar fuera por capacidad no equivale a marcar la ventana como flotante manual: el escaneo habitual vuelve a comprobar si cabe.

Al salir de «Mostrar escritorio», las identidades nuevas quedan pendientes de admisión flotante incluso si ya existe su entrada gestionada. Durante los dos segundos siguientes, las muestras existentes del compositor pueden descubrir identidades publicadas tarde, incluso fuera de pantalla durante la barrera de geometría de Spaces. La barrera no espera por esas flotantes. Cada identidad se clasifica una sola vez; la clasificación pendiente sobrevive a la barrera sin ampliar el plazo ni añadir sondeo. Las colocaciones pendientes de ventanas ya gestionadas se cancelan antes de avanzar la animación. En la herencia de pestañas nativas, una flotante entrante independiente prevalece sobre un origen tiled, pero una pestaña inactiva sigue el estado actual de la activa.

La salida explícita a flotante usa `floating_frame`: tamaño actual acotado entre un mínimo cómodo —hasta 900 × 700 puntos, reducido en pantallas pequeñas— y el 85 % de cada dimensión útil; posición centrada en esa pantalla. El atajo y el menú de pestañas comparten ese cálculo y reutilizan la animación o escritura única configurada. Las restricciones de tamaño propias de cada aplicación pueden limitar el resultado. Las flotantes automáticas no cambian de geometría.

Preferencias: `tile.enabled`, `tile.off.<SpaceID>`, `tile.layout.<SpaceID>.<DisplayID>`, `tile.layout.<SpaceID>` histórica, `tile.default.landscape`, `tile.default.portrait`, `tile.simple`, `tile.mods`, `tile.key`. La selección de plantilla consulta primero el contexto, después la clave histórica y, solo si ambas faltan, el valor predeterminado de la orientación del área útil de destino (alto mayor que ancho → vertical; resto → apaisada). Ausencia o valor inválido del predeterminado conserva Espiral; un `0` explícito histórico sigue migrando a Espiral, sin convertirse en herencia. Creación, reconciliación, selector y previsualización de traslados comparten esta resolución, con las áreas ya disponibles, sin consultas nativas ni relojes nuevos. Los ajustes usan selectores AppKit y desplazamiento nativo para conservar el tamaño legible de los controles.

`tile.scenes.v1` guarda el nombre, UUID de monitores, árbol ordinal y bundle ID por puesto. Las entradas nuevas añaden el título AX, área útil, marcos, rejilla local y grupos de AMSpace; no guardan PID/ID nativos, referencias AX ni rutas de documentos. `tile.scenes.shortcuts` asocia una ranura Carbon estable con el UUID de la biblioteca. La carga identifica primero las ventanas vivas capturadas y luego usa títulos no ambiguos. Solo las entradas antiguas, que carecen de títulos, usan la selección por aplicación y destino.

La carga muestra un plan AppKit y vuelve a validar las identidades antes de actuar. Usa Launch Services sin activar para las apps que no están en ejecución, recupera apps ocultas solo si sus ventanas pertenecen a escritorios visibles y restaura ventanas minimizadas de esos mismos escritorios. Conserva las coincidencias previas y no ejecuta el reloj de mosaico durante los quince segundos máximos de preparación. Un reparto parcial requiere decisión explícita. No cambia de escritorio ni abre documentos por su cuenta.

Si se está estabilizando un escritorio, la solicitud dura como máximo tres segundos y se cancela si cambia el destino. La colocación reconstruye exclusivamente los grupos guardados, contrae puestos omitidos y recupera marcos exactos en áreas equivalentes. Se minimizan las ventanas compatibles sobrantes de los destinos participantes, incluidas las pantallas guardadas vacías; nunca se cierran. Si aparece una nueva sobrante no autorizada, se presenta un plan nuevo. AX y WindowServer confirman los marcos y los Spaces antes de cambiar el modelo; ante un fallo se intenta recuperar los marcos anteriores y deshacer las minimizaciones.


### Proporciones, transiciones y reglas por aplicación

Las ocho plantillas producen árboles de divisiones cuyas proporciones compensan la separación entre filas y columnas. Al construir bandas o filas, cada rama pasa directamente al árbol padre. Al proyectar una distribución ya editada sin rejilla, restricciones, grupos ni centrado, basta leer el árbol guardado y calcular los rectángulos sobre el área actual.

Cuando hacen falta límites, `Node::measure` obtiene juntos el ancho y el alto de cada hoja y agrega ambos de abajo arriba. Cada división guarda temporalmente los dos mínimos sobre su eje y el desplazamiento hasta su segunda rama. El ajuste de proporciones, la rejilla y la simetría consultan esa misma tabla mientras la estructura permanezca fija. La medición visita cada nodo una vez. Los grupos incluyen los mínimos de las pestañas ocultas y la altura de cabecera. La tabla se descarta al terminar el cálculo.

Un gesto conserva el árbol inicial y su área. Para cada muestra se resuelve la misma geometría visible que usa `frames`, con mínimos y rejilla. Se busca la ruta hasta el hueco una vez y se reutiliza para todos los bordes de la muestra. Así se identifica la frontera correcta incluso si ninguna línea de la rejilla cabe entre los mínimos de dos aplicaciones. Redimensionar parte siempre de la referencia inicial para evitar deriva.

El ajuste en vivo de las vecinas dispone de medio intervalo de refresco, con un máximo habitual de 4 ms. Si se agota al validar la primera muestra sin haber iniciado una escritura, el siguiente movimiento admitido puede usar hasta 8 ms, siempre dentro del medio intervalo. Esta excepción se consume una sola vez. Se comprueba el plazo entre las consultas a Quartz, Space y AX. Cada lectura de identidad y escritura provisional AX de la vecina solicita un límite de 4 ms y después se recupera el límite ordinario. Las aplicaciones aplazadas quedan fuera de ese ajuste. No se repite una escritura rechazada ni se crea un temporizador para recuperar una muestra. La colocación final al soltar valida su propio destino.

La admisión, el selector y la reconciliación reutilizan los marcos que acaban de validar. Si cambia la distribución para rescatar un hueco demasiado pequeño, se vuelven a calcular. La coincidencia exacta del orden visible con el del escritorio permite omitir las comprobaciones de altas y bajas. El área, los límites físicos y la rejilla se aplican de nuevo en cada cálculo.

Las transiciones decorativas guardan origen, destino y tiempo monotónico; el caché `applied` no convierte los fotogramas intermedios en posición confirmada. Un gesto, un cambio de Space, la suspensión o la pérdida de autorización interrumpen la animación. `tile.animate = 0` y Reducir movimiento omiten la interpolación, no la confirmación nativa del resultado. La colocación tras soltar no vuelve a animar un movimiento ya realizado por el usuario.

`tile_rules.rs` persiste `tile.floatingApps` como diccionario bundle ID → nombre visible en NSUserDefaults. El selector nativo NSOpenPanel obtiene los bundles sin lanzarlos. La regla solo se consulta al incorporar una ventana al gestor, por lo que una elección manual de tile no se revierte en el siguiente sondeo. Las pruebas de persistencia utilizan una suite separada, sin modificar las preferencias del usuario.


### Correcciones de flotantes, cobertura y coste de animación

El conjunto `floating` cambia por acciones explícitas, reglas iniciales, Mostrar escritorio o destrucción/reutilización de la identidad. Una flotante no participa en los destinos ordinarios de arrastre: moverla no la reinserta. La zona superior habilitada sí permite capturar su movimiento para solicitar una vuelta explícita al mosaico al soltar. No se restaura su geometría al desactivar el mosaico.

`DragOrigin` distingue ventanas en mosaico, flotantes y visibles sin hueco. Estas últimas siguen en el inventario aunque la plantilla haya rechazado su tamaño mínimo. Pueden usar la zona superior si el PID y el ID figuran en el último inventario visible del escritorio activo. Sin destinatario en la pulsación inicial se exige un marco previo estable y movimiento de esa misma ventana. Al confirmar se conserva la distribución de las demás ventanas y el mínimo conocido para validar un retorno inmediato.

`tile_manager/float_drop.rs` define el recuadro superior y su presentación pasiva: centrado en el área útil de la pantalla del cursor, bajo la barra de menús. Reutiliza el panel, las vistas y el estilo de las zonas de apilar/intercambiar —fondo oscuro translúcido, radio de 12 puntos, texto claro y resaltado azul— al cambiar de acción, pantalla o hover. No consulta AX, captura ventanas ni añade un reloj.

La zona aparece solo durante movimiento real, no al seleccionar contenido o redimensionar. El cursor dentro reserva ese destino sobre los destinos ordinarios; salir descarta inmediatamente la intención flotante. Solo un mouse-up nativo dentro confirma, revalidando PID/ID, modelos, áreas y pertenencia nativa a la pantalla elegida. Cambiar de Space, modificar la geometría de una pantalla, pausar o perder permisos cancela por las rutas existentes. Se eliminó el detector de agitación y su pulso blanco.

La entrega de movimiento se limita al gesto capturado. El atajo y la zona superior comparten la operación flotante/mosaico: antes de mutar ambos modelos se calcula si cabe la ventana con los mínimos conocidos. Un traslado entre pantallas solo se confirma con pertenencia nativa; hacer flotante no modifica la distribución del monitor de destino. La clave histórica `tile.shake` conserva la desactivación elegida por el usuario sin mantener el detector de agitación.

La incorporación a una plantilla no personalizada solo actualiza su orden: no construye los árboles y rectángulos de todos los estados intermedios. Las distribuciones personalizadas conservan el cálculo geométrico necesario para decidir la inserción y mantener sus proporciones.

Cancelar una transición invalida su destino pendiente. La reconciliación compara WindowServer con los frames esperados, incluso si el modelo no ha cambiado. Los tamaños impuestos por una app se registran junto con destino y geometría observada; solo vuelven a intentarse si cambia alguno de ellos o se elige explícitamente una plantilla. La escritura final sigue tamaño → posición → tamaño → posición: evita límites por el monitor anterior y desplazamientos introducidos al redimensionar. El redimensionado final también compara geometría real en lugar del caché de solicitudes.

Las muestras usan un único instante monotónico por fotograma. La curva quintic tiene velocidad y aceleración cero en ambos extremos. Los pasos intermedios solo envían tamaño/posición si cambia ese atributo; la colocación completa y verificación AX se reservan para el final. La caché de pantallas caduca a los 500 ms y se invalida con las notificaciones de Space/pantalla; no se vuelve a enumerar NSScreen cada fotograma. El temporizador cambia de frecuencia solo al entrar/salir de movimiento y se elimina sin permiso AX. No se prometen tiempos de GPU ni cifras de consumo sin medición en una sesión autorizada.

Durante una animación se comparte la comprobación de presentación del inventario de ese turno. Antes de cada escritura se comprueban las barreras de entrada y presentación. Si han pasado al menos 8 ms desde la consulta, se vuelve a consultar el compositor, incluso entre dos atributos de una misma ventana. El plazo solo se evalúa al escribir.


### Rejilla y snapshot de tamaños

`Desktop.grid` cuantiza las fronteras de los árboles en coordenadas globales del área útil, compensando medio gap a cada lado. Se encaja cada frontera dentro de los mínimos de sus dos subárboles. Los campos persistentes `tile.grid.enabled`, `tile.grid.columns` y `tile.grid.rows` controlan esta función. El redimensionado parte de la geometría del modelo; para bordes exteriores traslada el delta a la frontera compartida opuesta. El hit test prioriza el handle de la ventana enfocada para no confundirlo con una vecina.

Las plantillas geométricas conservan su árbol ajustado durante movimientos: remapean las hojas según la nueva asignación de ventanas y actualizan la firma de orden sin borrar proporciones. Dwindle conserva sus proporciones al intercambiar y sigue permitiendo cambios de topología en inserciones laterales.

`tile.saved.<SpaceID>` guarda un snapshot textual versionado de plantilla, número de tiles, rejilla y árbol con proporciones. Las hojas usan índices de slot, nunca IDs de ventanas. El lector valida versión, profundidad, proporciones finitas, rejilla, número e identidad única de slots y ausencia de tokens sobrantes antes de cambiar el estado. La restauración requiere el mismo número de tiles y conserva las ventanas flotantes fuera del snapshot.


### Cambios de composición y de Space

Eliminar una ventana poda la hoja tanto del árbol Dwindle como del árbol personalizado de las otras plantillas, actualizando su firma de orden. Se colapsa solo su padre; las demás proporciones se mantienen. Insertar otra ventana en una distribución personalizada divide el destino dentro del árbol existente.

`NSWorkspaceActiveSpaceDidChange` invalida las escrituras que ya no pertenecen al contexto, incluso con el ratón pulsado. `space_quiet_until` pausa la geometría 400 ms desde el último aviso; los avisos consecutivos y la finalización de un cambio desde la barra renuevan ese plazo. El siguiente inventario autoritativo también detecta un Space distinto si faltó el aviso; no se busca periódicamente en reposo cubierto. Durante el asentamiento se comprueba la reentrada sin interpolación adicional: dos muestras estables durante 60 ms y el mismo suelo de 400 ms para el borde. Se conservan árboles y se prolongan las entregas y retenciones de monitor para que no caduquen dentro de esa pausa.

La muestra conserva PID, ID y Space de las ventanas de ambas pantallas. Si un monitor independiente conserva exactamente el Space y el área útil anteriores mientras cambia otro, el movimiento de ventanas completamente contenidas en el monitor estable no reinicia la espera del otro ni necesita una lectura AX adicional. Ventanas entre monitores, Spaces compartidos e inventarios incompletos mantienen la ruta conservadora. No se adelantan escrituras durante el deslizamiento.

La eliminación de objetos AX usa la lista global de WindowServer para preservar ventanas minimizadas/fuera del Space activo; una consulta fallida no borra estado. Solo las ventanas retiradas de la pila nativa pasan por la comprobación adicional de destrucción AX, necesaria para cierres AppKit que conservan ID y bounds. Las pestañas nativas inactivas se excluyen; una referencia inválida se contrasta con `AXWindows` antes de retirar su ID. Un traslado observado elimina inmediatamente la hoja del árbol de origen y descarta destinos/transiciones anteriores.


### Inserción y recuperación de Espiral

La inserción en un árbol personalizado de Espiral usa el último slot del orden, no el foco. El siguiente giro se deriva del eje y lado de la última división existente; no se infiere de la relación de aspecto ni de una profundidad que cambia al cerrar nodos. Las proporciones de los demás nodos se conservan.

`fit` mantiene la topología y limita ratios con los mínimos de subárbol, sin cambiar a cuadrícula. Si esa topología no cabe, el adaptador informa al usuario. La selección explícita de plantilla llama a `reset_template`, incluido seleccionar la plantilla ya activa, para permitir recuperar su estructura canónica.


### Intención espacial y varios monitores

El destino es `DropIntent::Screen(lado)`, `Window(id, zona)` o `Group(id)`. Los bordes de pantalla tienen prioridad, con una banda de 8 % del eje menor limitada a 28–80 pt; el resto usa zonas normalizadas dentro del tile. `proposed_drop` genera una copia completa del modelo que comparten preview y commit. El borde global envuelve el árbol restante; un borde local divide solo su destino; el centro conserva geometría e intercambia identidades. Las propuestas demasiado pequeñas se rechazan. Una espera de 70 ms estabiliza cambios de destino; salir de una zona válida oculta el fantasma inmediatamente.

Con **Agrupar como pestañas** activo (`tile.groups`, ausente = 1), el tercio superior de un hueco entrega `Group(id)`: `join_group` añade `id` a la tira de `target`, lo convierte en la pestaña visible y deja una única hoja para las dos ventanas, de modo que el número de hojas coincide siempre con el de `order`. Si `id` ya era hoja propia, esa hoja se colapsa; si pertenecía a otra tira, su hermana promovida conserva el hueco de aquella. `proposed_drop` comprueba antes el límite `Desktop::max_group_tabs` (`tile.groups.max`, predeterminado 5, ajustes 2–20): una admisión rechazada no muta ningún grupo; seleccionar un miembro existente sigue permitido aunque se haya reducido el límite. Cada tira se guarda en `Desktop::groups` como `members` más `active`. `sync_tabs` adopta la pestaña que el compositor muestra realmente antes de reconciliar; los miembros ocultos no son llegadas.

`draw_strips` pinta una tira por grupo de al menos dos miembros: tarjeta translúcida, icono de la app y título AX, con la pestaña seleccionada resaltada. El resultado `Copy` del título sigue vivo durante la conversión y el icono prestado se retiene mediante el retorno tipado de `msg_send!`. La firma de contenido incluye los IDs, títulos, iconos, selección y tamaño, no la posición. Un `NSScrollView` limita el ancho al hueco y permite recorrer tiras largas. Cada `NSButton` envía `selectTileTab:` con el ID; `activate_tab` valida identidad y pertenencia antes de enfocar y elevar. El panel es no activable, pero recibe esos clics; la captura de arrastre excluye su superficie solo cuando el panel está visible y en un Space activo. Las selecciones externas también actualizan la hoja a partir de la ventana frontal. `hidden_tab_frames` calcula los destinos de todos los miembros independientemente de si la hoja activa necesita colocación; la escritura oculta reutiliza verificación y restricciones acotadas. Los badges de intención siguen siendo transparentes al ratón.

Las tiras se reutilizan por `Workspace` (pantalla e ID nativo del Space) y miembros del grupo, no por su índice entre los escritorios visibles. AppKit permite ordenar estos paneles flotantes en cualquier Space, pero `Manager` controla su visibilidad explícitamente: oculta las tiras salientes y conserva las de las pantallas que no cambian. Una pertenencia comunicada por WindowServer al crear el panel no garantiza dónde aparecerá después. `trim_overlays` mantiene ocultas las tiras de grupos vivos de escritorios inactivos y retira las que ya no tienen modelo; un cambio de pantallas descarta la caché espacial.

La restauración visual no espera a la geometría. Al cambiar de Space o reactivar el mosaico, `resume_space_strips` solo ordena paneles del escritorio visible con el mismo grupo, selección y área útil. Si la notificación se adelanta, la reconciliación de reentrada vuelve a comprobar visibilidad. Se reutilizan controles y coordenadas sin AX ni colocaciones; una pausa manual no autoriza la restauración.

El indicador de arrastre usa `DropHint` sobre el hueco lógico original, no sobre el futuro rectángulo físico de la ventana agrupada. Entre huecos ya gestionados muestra ambas zonas, con el mismo `GROUP_DROP_FRACTION` que el hit-test: tercio superior para agrupar y resto para intercambiar. `PreviewContext` conserva las propuestas de ambas acciones, también las rechazadas por capacidad o mínimos. Un destino rechazado permanece visible pero sin resaltado de aceptación; oculta la preview anterior durante la histéresis. Las llegadas con divisiones de borde conservan su preview real y un indicador de colocación, sin anunciar dos zonas que no correspondan.

Los iconos alcanzan 72 pt y los textos se adaptan al espacio. `HintBadge` reutiliza panel y vistas al mover el destino o cruzar el separador; cambiar la selección solo retinta las placas existentes. Solo tamaño, tipo de destino o disponibilidad reconstruyen contenido. Son capas de color translúcido, sin blur añadido, captura de ventanas, consultas AX ni temporizadores nuevos.

`Desktop::frames` conserva los huecos lógicos del árbol y del hit-test. `window_frames` transforma esos mismos rectángulos sin una segunda asignación: para grupos de dos o más miembros reserva `TAB_BAR_HEIGHT` (22 pt) y `TAB_BAR_GAP` (4 pt). Colocación AX, miembros ocultos, previews y miniaturas personalizadas usan los rectángulos físicos. `window_frame`/`slot_frame` convierten ambos sentidos al redimensionar; el mínimo del grupo añade la reserva al máximo de los mínimos físicos de sus miembros. La barra queda encima de la ventana, dentro del hueco lógico, alineada a la izquierda con 8 pt de margen salvo `tile.groups.centered=1`. Un singleton no reserva cabecera.

La selección comprueba si el PID tiene una pestaña inactiva en otro grupo visible. En ese caso evita `AXFrontmost`: macOS puede elevar todas las ventanas de esa app, aun cuando el foco AX y la selección del otro grupo no cambien. La ruta dirigida activa el ID nativo y aplica `AXMain`, `AXFocused` y `AXRaise` solo a esa ventana; si el proceso ya es el activo, omite la activación. Si falla la ruta dirigida, no se cae a una activación que vuelva a exponer el otro grupo.

Cada botón usa `AMSpaceTabPan`, subclase de `NSPanGestureRecognizer` con umbral de 6 pt: el reconocedor nativo acepta incluso 1 pt. `AMSpaceTabButton` descarta el mouse-down diferido que AppKit puede reproducir al cancelar un pan reconocido, sin bloquear `performClick:` ni el clic siguiente. `dragTileTab:` entrega coordenadas nativas de ventana a `Manager::tab_drag`. Dentro de la barra, con tolerancia de 12 pt verticales y 24 pt en los extremos, se calcula una inserción por los centros de los títulos, excluyendo el miembro arrastrado. La conversión a coordenadas de documento respeta el scroll; el movimiento cerca de los extremos desplaza el contenido sin reloj nuevo. Un marcador reutilizado muestra la inserción, sin reconstruir controles durante el gesto.

Fuera del corredor se clasifican los huecos virtuales finales de la plantilla con `slot_drop_intent`, tanto para miembros activos como ocultos. `TabDrag` conserva el modelo original para validar y una distribución provisional independiente para elegir cualquier posición; no hay un destino fijo a la derecha. Los hitboxes se construyen una vez sin mínimos específicos de apps: un rechazo en una posición inicial no oculta otra que sí cabe. Cada propuesta resaltada restaura los mínimos reales y valida el reparto. Apilar opera sobre el modelo original, no sobre una separación provisional; volver al grupo de origen conserva su orden y no constituye una admisión nueva. Solo un cambio de intención recalcula la propuesta durante el movimiento, y `Ended` la revalida con el punto final. No hay consultas AX ni reconstrucción de controles para calcular cada destino.

Si llega una acción de pestaña mientras AX mantiene ocupada la interfaz, la cola registra una única entrega pendiente. Al liberar la interfaz, si la cola contiene exclusivamente gestos de arrastre y acaba en fin, cancelación o fallo, se procesa en ese momento con las mismas comprobaciones de caducidad y validez. Los clics, los cierres y las previsualizaciones en curso conservan la entrega diferida.

Solo `Ended` confirma tras revalidar identidad, pertenencia, área y modelo. La reordenación conserva la selección por ID, el árbol, los rectángulos y las colocaciones pendientes; no enfoca ni eleva ventanas. `Desktop::reorder_tab` rota el tramo afectado in situ, sin asignar memoria, y no aplica el límite de admisión a miembros existentes. Una separación rechazada por mínimos no impide reordenar. El mouse-up global abre una gracia acotada de 350 ms para recibir `Ended`; si no llega se cancela sin mutación. Separar o hacer flotante invalida las colocaciones del escritorio afectado.

El pan también ofrece la zona superior de flotante en el área de origen de su grupo. No confunde un cursor en otro monitor con una ventana nativa ya trasladada. Dentro del corredor de la barra prevalece reordenar; fuera, el recuadro comparte el overlay de flotante y solo su interior selecciona esa acción. La conversión a coordenadas AX usa el frame conservado de la tira, sin consultar pantallas por movimiento. `Ended` recalcula con su punto final y reutiliza `float_tab`, independiente de la capacidad de un nuevo tile; conserva el centrado/tamaño y la transición existentes. Salir, cancelar, desactivar o volver a la barra retira la intención y el recuadro.

En un segundo mosaico visible, el pan dibuja la propuesta de llegada con la plantilla de ese escritorio. Solo `Ended` pide el traslado: si los monitores comparten Space, basta colocar el marco por AX; si tienen Spaces separados, el puente nativo debe confirmar primero la pertenencia de la ventana. La entrega acotada reutiliza el reloj del mosaico, sin escanear el inventario general durante la espera. Dos muestras consecutivas como destino por AX y WindowServer autorizan cambiar ambos modelos y colocar sus vecinos por la misma vía directa que un arrastre de título. Si cambia el contexto o no hay confirmación, no se aplica el plan; se reconcilia la ubicación real.

La × es un `NSButton` hermano del botón de selección, sin reconocedor de arrastre, con 22 pt de ancho reservados y etiqueta accesible «Cerrar ventana: …». `closeTileTab:` llama a `Manager::close_tab`, que rechaza transiciones, gestos, identidades obsoletas y foco protegido. Selecciona explícitamente el miembro oculto para que cualquier confirmación sea visible y solicita `accessibility::request_close` (`AXCloseButton` + `AXPress`, con tipo CF y habilitación comprobados). No elimina el miembro ni asume que la petición haya cerrado la ventana: los observadores y la reconciliación existentes confirman su desaparición. La UI no llama a `settle_focus` tras cerrar, para respetar posibles diálogos de guardar.

La reconciliación también reconoce los cierres de `NSWindow` retenidas: macOS puede conservar su ID y bounds después de `performClose:`. Para una ventana fuera de los candidatos visibles, el estado nativo `ordered-in=false`, `kAXErrorInvalidUIElement` y una lectura válida de `AXWindows` sin ese ID confirman la retirada aunque continúe en la lista global. La última comprobación evita confundir una referencia AX antigua con una ventana reabierta; se comparte por PID durante esa pasada. Se excluyen las pestañas nativas inactivas. No se infiere cierre de un fallo AX genérico ni de minimización/ocultación. Se reutiliza la reconciliación existente, sin un temporizador de cierre.

`ui_tabs.rs` conserva selección, cierre y pans mientras AX ocupa la UI: FIFO fija de ocho entradas, control original retenido, caducidad de 350 ms y una única entrega temporal reemplazable de 10 ms. El callback captura fase y coordenadas antes de diferir: no consulta después el estado mutable del reconocedor. Los movimientos consecutivos del mismo control se fusionan; `Began` y `Ended` mantienen orden y punto propio, sin cola dinámica. Caducar o desbordar un pan cancela la intención y descarta sus límites pendientes; reconfigurar cancela también el gesto. Un control retirado, oculto o fuera del Space activo no puede ejecutar su acción después. Las guardas se evalúan al entregar; no hay trabajo de entrega en reposo.

La presentación conserva el material oscuro nativo y limita el fondo al ancho visible de la tira. El borde redondeado, el contraste de selección y la sombra del panel se establecen al construir las vistas. Cada pestaña conserva un área de seguimiento nativa: entrar o salir solo cambia la transparencia del botón de cierre inactivo, no su geometría ni su acción. No se añaden relojes, animaciones continuas ni consultas AX; los paneles y su contenido siguen reutilizándose mientras su firma no cambie.

La pestaña muestra un asa y cursores nativos de mano abierta/cerrada; la × conserva su control y hit-test independientes. `AMSpaceTabPan` captura `modifierFlags` del evento antes del despacho de AppKit. La FIFO conserva ese valor junto a fase y punto: mantener ⌥ fuerza colocación independiente fuera de la barra y el modificador de `Ended` decide el commit. No hay monitor global de teclado.

El submenú «Colocar en…» usa los mismos huecos finales virtuales y la misma validación de mínimos que el arrastre. Muestra posiciones rechazadas deshabilitadas con su motivo. El contexto retiene el modelo y área relevantes para rechazar una selección obsoleta; no interpreta un índice antiguo sobre una distribución distinta.

Los rechazos de hover conservan un motivo legible sin colorear la zona como aceptada. Se reutilizan los paneles y los resultados de propuestas mientras no cambie el contexto, sin repetir AX ni resolver una distribución por cada movimiento dentro del mismo destino.

El monitor global de ratón recibe copias asíncronas. El down prioriza los campos públicos de `CGEvent` de ventana destinataria y PID sobre un hit-test tardío en su coordenada original; obtiene los bounds actuales por ese ID y conserva el snapshot hasta entregarlo. Si el destinatario conocido desaparece no busca otra ventana en ese punto. Los eventos sin esos campos conservan la búsqueda geométrica anterior.

Durante un gesto de ratón, una tira con miembros, selección y tamaño idénticos reutiliza títulos/iconos y controles: no consulta AXTitle por fotograma. Al soltar vuelve a la reconciliación normal. Los escritorios sin grupos no clonan su árbol para dibujar tiras inexistentes. El badge de intención solo reconstruye contenido al cambiar de símbolo, no al trasladar su panel.

Cambiar/restaurar plantilla o confirmar redimensionado cancela las colocaciones anteriores de **todos** los miembros de sus grupos, no solo de las hojas activas. La restauración de geometría al desactivar exige identidad PID/ID, coincidencia AX y Space nativo actual; una consulta fallida, un traslado o la desaparición de pantalla no autorizan escribir coordenadas retenidas.


Los árboles en memoria se indexan por `(DisplayID, SpaceID)`. Las áreas usan `visibleFrame`, convertido con la altura del monitor primario a coordenadas AX globales en puntos, incluyendo coordenadas negativas. La pertenencia se determina por mayor solapamiento dentro del Space nativo, evitando mezclar monitores que comparten Space. El identificador SkyLight `Main` se expande a las pantallas conectadas. Los perfiles geométricos usan `tile.saved.<SpaceID>.<DisplayID>` y leen también la clave histórica por Space; aún no son perfiles portables por UUID.

El gesto distingue el redimensionado iniciado en un borde del cambio de tamaño nativo al cruzar a otra pantalla. Al soltar entre monitores, una entrega pendiente de hasta 700 ms espera la pertenencia nativa antes de modificar origen y destino. Durante esa espera no se recoloca de vuelta al origen. Suspender, desactivar o comenzar otro gesto elimina la entrega. La animación sigue usando el compositor nativo y el preview es un único panel sin captura de entrada.


### Selector de plantillas y estabilidad al cruzar monitores

`tile_picker.rs` presenta un NSPanel no activante con ocho botones accesibles para las plantillas integradas, más una tarjeta por cada plantilla guardada, con miniaturas de orientación real y un único contenedor de previsualización. NSTrackingArea actualiza el hover por eventos, sin sondeo adicional. Teclado: números (1–8 y 9/0 para las dos primeras plantillas guardadas), flechas, Tab, Intro y Escape. El gestor de foco y la distribución quedan suspendidos mientras el selector está abierto. Cambiar de Space, desconectar/rotar pantalla, perder foco o suspender cancela. Solo confirmar modifica el modelo y valida de nuevo monitor, Space, área y conjunto de ventanas. Una tarjeta guardada está habilitada si tiene el mismo número de huecos que el mosaico actual y sus rectángulos caben en el área; las demás aparecen deshabilitadas.

La galería mantiene el tamaño legible de sus tarjetas y usa un `NSScrollView` vertical cuando la biblioteca excede el alto útil. Las miniaturas y botones pertenecen a su documento, no al panel; al cambiar la selección con teclado se llama a `scrollRectToVisible:`. La escala depende del ancho disponible, no del número de plantillas.

Las escenas ocupan una sección separada de las plantillas. El selector resuelve las miniaturas desde los marcos y bundles guardados para el perfil activo, sin leer imágenes de las ventanas. Una escena tiene un UUID y un atajo para ambos perfiles: portátil (una pantalla) y estación (dos o más). Si falta la variante activa se puede usar la otra, ajustada al área útil principal; una captura histórica multipantalla solo tiene autoridad sobre la entrada que coincide con el UUID actual de la principal. La tarjeta, la biblioteca y el atajo global comparten revisión y confirmación. Ni el puntero ni la pantalla con foco sustituyen a `CGMainDisplayID`.

La carga empareja por bundle: reserva identidades vivas, prefiere un título coincidente y usa pantalla y distancia al marco para resolver los demás puestos. Un título diferente no obliga a lanzar otra ventana. Las peticiones de apertura son temporales y por app: primero recuperan ventanas existentes, luego usan un comando AX inequívoco de nueva ventana o Launch Services. Solo se repite tras progreso observado; no hay reloj en reposo. El orden ordinal de cada grupo conserva los índices de las pestañas de AMSpace y el puesto de la pestaña activa representa la hoja del mosaico. No se controla el contenido de las pestañas internas de las apps.

Al guardar, se vincula cada pantalla física a su escritorio normal visible; el UUID de ese escritorio queda como metadato. Al restaurar, cada puesto usa el escritorio visible de su pantalla guardada, sin navegación ni candidatos de otros Spaces. La confirmación y la transacción comparten el inventario de todos los escritorios visibles y la geometría de los monitores. Una pantalla guardada que ya no está disponible para esa distribución impide la carga automática, y un cambio de contexto durante la operación la interrumpe.

Las tarjetas personales y su preview grande se calculan sobre una copia del `PickerContext.desktop`, con identidades, grupos, reserva de cabecera, mínimos de aplicaciones y rejilla del contexto. No se usa el ejemplo ordinal de la biblioteca para decidir si una plantilla cabe. Solo las miniaturas de plantillas rechazadas pueden mostrar ese ejemplo; no habilita aplicar ni dibuja un destino válido.


Los índices históricos 0–3 de Layout se conservan. Los índices 4 y 5 añaden tres/cuatro divisiones principales: columnas en horizontal, filas en vertical. Los excedentes se distribuyen en el eje secundario y las ventanas insuficientes llenan toda el área. `tile.layout.<SpaceID>.<DisplayID>` tiene prioridad sobre la preferencia histórica por Space. Carbon distingue ambos atajos por EventHotKeyID; un manejador devuelve eventNotHandled si el evento corresponde al otro.

El arrastre fija su intención al primer movimiento/redimensionado observado. Un cambio de tamaño automático al entrar en un monitor vertical no modifica el árbol del origen. El monitor del cursor determina el destino, evitando la ambigüedad de las bandas de borde compartidas. Sin zona concreta al soltar en otra pantalla, se usa la plantilla del destino.

Después de confirmar una transferencia, la propiedad del monitor se retiene durante un plazo máximo de 1,2 s para tolerar frames antiguos de WindowServer; no se interpola desde una pantalla a otra. Un Space nativo distinto, un nuevo gesto sobre esa ventana o la desaparición del monitor invalida esa retención. Los tamaños mínimos impuestos por aplicaciones se registran también en las colocaciones directas para no volver a clasificar una ventana por el área que sobresale del monitor vertical.


Una coincidencia de AX y WindowServer permite confirmar antes del plazo de 60 ms. Si aún difieren, el vencimiento permite un solo reintento; tras otros 60 ms se distingue un límite estable de una lectura desconocida. No iniciar otra animación hacia el mismo destino ni inferir mínimos sin geometría legible. Nuevo gesto, transferencia y cancelación descartan escrituras diferidas antiguas.

Iniciar una transición elimina la verificación del destino anterior. Cada verificación comprueba primero la pertenencia nativa al Space, también antes de registrar una restricción. Las notificaciones de configuración de pantallas y los cambios detectados en el área útil cancelan escrituras y gestos pendientes, descartan retenciones de monitor y límites anteriores, y fuerzan reconciliación sin animación durante el asentamiento. El botón del ratón permanece marcado como pulsado hasta soltarlo para impedir recapturar un gesto cancelado.

La activación invalida el inventario sin descartar restricciones estables. Solo un destino o marco observado diferente, o elegir explícitamente una plantilla, permiten volver a intentarlo. Un gesto exige movimiento del cursor superior a 3 pt y cambio real del marco; un clic inmóvil o una acción de teclado no cambia las proporciones por accidente.

`MembershipGrace` conserva durante 650 ms la hoja de una ventana gestionada sin confirmación nativa suficiente. Una ventana visible con PID, Space y solapamiento físico confirmados conserva su hoja durante un fallo AX más largo, sin escribir su geometría mientras sea incierta. Recuperarse reinicia el plazo; un cierre o traslado nativo confirmados no se retienen en el origen. Una consulta fallida a WindowServer no se interpreta como escritorio vacío. Antes de animar o verificar se comprueban PID e ID visibles, y al reutilizarse un ID por otro proceso se elimina su estado anterior completo.


### Escrituras AX durante las animaciones

La geometría final se redondea por bordes para conservar gaps. Un fallo intermedio no cancela la escritura final. Solo un gesto real de movimiento/tamaño interrumpe las transiciones; un clic en el selector no invalida el destino. La visibilidad se consulta en lote a WindowServer durante la animación, sin leer AXFullScreen/AXMinimized por ventana y fotograma.

La transacción final escribe tamaño, posición, tamaño y posición: la segunda escritura de tamaño evita límites impuestos por el monitor de origen y la última de posición corrige desplazamientos que la aplicación pueda introducir al redimensionarse. El resultado se decide por las dos escrituras finales y se comprueba después mediante WindowServer.

El reloj de cada transición se inicia en su primer fotograma: preparar sesiones AX para varias aplicaciones no consume la duración de animación. Los destinos preparados en una misma reconciliación comparten el inicio del siguiente fotograma. Solo una escritura aceptada actualiza `last`, y no se ejecuta la enumeración AX completa mientras queden transiciones activas. Las notificaciones de pantalla/Space y los gestos reales siguen cancelando el lote. El selector utiliza `refresh_for_picker`, que actualiza el modelo sin colocar ventanas; confirmar cancela los destinos antiguos solo de las ventanas de su contexto antes de aplicar el reparto nuevo.

Una animación activa conserva la cadencia de movimiento aunque otra ventana esté en verificación o haya una reconciliación pendiente. Las barreras de Space siguen teniendo prioridad. El lote comparte el índice `(PID, ID) → marco` de WindowServer con el verificador. Antes del plazo de reparación no se lee la geometría AX de una ventana cuyo marco visible aún no corresponde al destino. Si se pierde la lectura del inventario, no se interpreta como un escritorio vacío: se cancelan escrituras pendientes, se conserva el árbol y se reintenta con la cadencia ordinaria.

Si AX reentra mientras la UI procesa un fotograma, el tick periódico ocupado se descarta: el siguiente usa tiempo real, no reproduce el fotograma perdido ni programa un segundo reloj. La petición explícita que reanuda Mosaico tras recuperar Accesibilidad sigue teniendo entrega diferida.

La geometría original de una ventana conserva su área de referencia. Restaurarla en otra área remapea proporcionalmente su posición y limita el tamaño para mantenerla dentro del monitor de destino. En Spaces compartidos se calcula en una pasada el mayor solapamiento y el del monitor anterior. Se conserva este último si alcanza el 95 % del mayor y el solapamiento es positivo. Sin un propietario confirmado, un empate exacto deja la asignación pendiente hasta tener evidencia suficiente. El orden de enumeración de pantallas es irrelevante. Ni el margen ni una retención pueden anular una transferencia nativa confirmada o recuperar un monitor desconectado.

El borde compara su geometría con WindowServer y conserva el último estilo pintado (grosor, color, radio y escala) y la máscara aplicada. No realiza `setFrame` ni repintados redundantes, y no hay llamadas de ordenación relativa a ventanas ajenas. Los eventos de su propio panel se ignoran. Se observan las ventanas normales y flotantes para actualizar oclusión; una notificación de orden no selecciona otro objetivo. Los subroles desconocidos no excluyen ventanas reales: únicamente se rechazan roles auxiliares reconocidos como menú, tooltip o popover.

`GeometrySession` conserva temporalmente el estado app-level AXEnhancedUserInterface. Las transiciones de una misma aplicación comparten la sesión; la última referencia restaura el valor original, también al cancelar. Las escrituras finales y los reintentos adquieren la misma sesión. La motivación y el antecedente técnico se documentan en [Rectangle PR #285](https://github.com/rxhanson/Rectangle/pull/285). No se copió código de Rectangle.


### Sugerencias de atajos

Se conservan los cuatro índices originales de teclas/modificadores para mantener preferencias. El catálogo actual se define en `KEYS` y `MODIFIERS` de `tile_hotkey.rs`, con límites derivados de la longitud de cada catálogo. `CopySymbolicHotKeys` excluye combinaciones habilitadas del sistema; después se prueba `RegisterEventHotKey` con `kEventHotKeyExclusive`, liberando cada candidato inmediatamente. Los registros definitivos también son exclusivos. Antes se usaba opción cero, que admite compartir una combinación entre procesos y no prueba disponibilidad global.

Buscar devuelve hasta seis candidatos y excluye el atajo flotante. Usar registra de nuevo para detectar carreras con otras apps. No se desregistran los atajos actuales durante la búsqueda ni se cambian preferencias hasta que el usuario aplica una sugerencia. Los menús internos de aplicaciones no son enumerables por esta API; esa limitación se comunica en ajustes. Fuente de constantes y contrato: CarbonEvents.h del SDK de macOS instalado.

## Atajos y traslados por teclado (0.7)

`tile_hotkey` conserva los índices históricos de teclas/modificadores y las acciones Float/Layouts. Añade IDs de acción disjuntos para nueve escritorios, nueve envíos y dos direcciones de pantalla. Carbon mantiene reservas exclusivas y la entrega en la liberación de la tecla, como antes. `shortcuts` reúne la configuración, detecta duplicados y aplica cambios de varias preferencias como una transacción; el rechazo restaura también la ausencia original de una clave.

El modo prioritario instala un event tap activo de sesión en un hilo con run loop propio, sin temporizador de sondeo. El callback solo compara tecla/modificadores, mantiene las liberaciones consumidas y encola la acción; no consulta AX ni modifica ventanas. El apagado se solicita con un bloque del run loop y se espera al hilo antes de liberar objetos. El arranque usa confirmación entre hilos y referencias CF explícitas para que un timeout no deje interceptores huérfanos. Los timeouts del tap permiten reactivarlo; una desactivación explícita por usuario/sistema se respeta. La entrada segura protegida la retiene macOS y se comprueba de nuevo en el hilo principal. Se descartan acciones antiguas (>350 ms), deshabilitadas o pertenecientes a una generación anterior de configuración.

`window_move` captura la ventana activa por PID/ID y contrasta su geometría AX con WindowServer. El origen debe coincidir con un escritorio visible real. Se rechazan modales, fullscreen, minimización, membresía ambigua, entrada segura y ratón pulsado. La dirección de monitor se decide por centros y proximidad, no por el orden de NSScreen. `spaces::desktop_ids_for_display` también contempla Spaces compartidos.

`Manager::prepare_keyboard_transfer` prepara una copia de la distribución de destino mediante `arrival_proposal`. Antes de preparar la llegada refresca la pertenencia nativa del destino, también con caché existente, y omite flotantes y ventanas auxiliares. Mantiene las ranuras conocidas durante una falta temporal de AX si la pertenencia nativa sigue siendo válida. Una entrada nativa sin ventana AX verificable no veta el envío completo: se conserva su geometría y se deja para la reconciliación al entrar. Para las ventanas ya gestionadas se reutiliza su referencia AX validando propietario e ID. No confirma árboles antes de la operación nativa. `sky_bridge` localiza la entrada exacta de la operación asíncrona en la imagen SkyLight cargada: comprueba comandos Mach-O, offsets de __LINKEDIT, nombres completos, tipo N_SECT y dirección dentro de segmentos ejecutables. No busca patrones de instrucciones ni escribe en memoria. La motivación y el antecedente están en yabai; se incluye su licencia MIT.

Mientras se espera, se pausa el trabajo de tiling y foco del cursor. Se confirma PID/ID y pertenencia al Space durante dos observaciones consecutivas. El cambio de monitor usa AX tras confirmar el Space y permite un único reintento de geometría; el origen permanece inmutable hasta confirmar. El plazo global es de dos segundos. Ratón, suspensión, cierre, pérdida de Accesibilidad o desaparición del destino evitan nuevas escrituras. Solo una llegada confirmada confirma el modelo, conserva el estado flotante y crea una retención breve del monitor. Un fallo no activa la propuesta guardada; la conciliación normal vuelve a observar la ubicación nativa.

Tras confirmar la llegada nativa se colocan las ventanas de la propuesta en el escritorio oculto mediante AX, sin activación ni animación. Se conservan referencias antes del traslado (AXWindows puede omitir ventanas ocultas) y se revalidan propietario, ID, Space, flags y capacidad de redimensionado antes de cada escritura. La colocación tiene dos intentos, separados al menos 180 ms, con límite de 600 ms; si el destino se hace visible, se detiene y lo reconcilia la ruta habitual. Las apps que rechacen la colocación oculta conservan la barrera de reentrada como alternativa. Con el ajuste de permanecer en origen desactivado, el cambio al destino se solicita después de confirmar el traslado. La ruta de selección de escritorio por gesto permanece intacta: la alternativa que solo cambiaba el Space reportado se descartó tras la comprobación física.

El traslado conserva las geometrías de origen/destino del plan y una instantánea de las pantallas participantes. Antes de escribir o confirmar compara ID, frame, área útil y escala con la configuración real: una rotación, reordenación física, cambio de escala o desconexión cancela coordenadas antiguas. La comparación no depende del orden de NSScreen ni de cambios en un monitor ajeno.

## Plantillas personales y reentrada (0.8, candidata)

`custom_templates` guarda nombre y distribución serializada por índices ordinales de hueco, sin IDs nativos. La biblioteca se valida al leer, no reemplaza nombres duplicados y permite borrar una entrada sin cambiar el mosaico. `custom_context` refresca el modelo sin colocar ventanas y fija la pantalla de la ventana de gestión; el Space actual se resuelve antes de cada acción. Aplicar valida pertenencia, área, número de ventanas y mínimos, conserva la rejilla actual y confirma solo el contexto elegido.

Al cambiar de Space se descartan el gesto y sus candidatos, sin desbloquear un botón físico todavía pulsado ni perder un handoff ya preparado. `reentry_preserved` identifica los contextos que conservaron Space y área; sus animaciones/verificaciones siguen con su presupuesto original en lugar de reiniciarse. La entrega de atajos con estado prestado se difiere 5 ms con límite de 350 ms y generación vigente. El diagnóstico de General lee la instancia real y separa el historial de traslados de los errores genéricos de tiling.

## Organización inteligente

El selector reutiliza la lista de propietarios que necesita para los iconos y las propuestas validadas por `PickerContext::preview`. Para 2–12 huecos puntúa la dimensión más ajustada de todas las ventanas respecto a 720 × 480 puntos, con un máximo de 100. Resta hasta cinco puntos según la proporción de ventanas cuyo marco cambia. Una plantilla favorita puede sumar 15 si no empeora el ajuste. La mejora neta debe superar ocho puntos. Ni una estrella ni la ausencia de consejo alteran el orden, la selección inicial, la validación al confirmar o los atajos.

`smart.mode` utiliza 0 para desactivado, 1 para geometría y 2 para aprendizaje. Solo el último modo consulta patrones para recomendar. `smart.choices.v1` contiene hasta 64 filas recientes de tipo H/V (orientación, índice persistido de plantilla, contador y multiconjunto de identificadores de bundle) o S (cero, contador y pareja origen → destino). El contador se satura en 255. El orden de actualización sustituye a las marcas de tiempo. `smart.excluded` guarda los identificadores excluidos. Solo las acciones aceptadas por el modelo se cuentan, independientemente de la posterior respuesta de AX. La revisión y el borrado están disponibles en cualquier modo.
