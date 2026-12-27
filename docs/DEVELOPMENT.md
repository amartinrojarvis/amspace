# Desarrollo y diagnóstico de AMSpace

## Estado de referencia

Referencia al crear esta guía: **0.9.6, build 61**. El informe de traslado del otro equipo se aclaró como grupo de atajos desactivado. 0.8.0 añadió plantillas con nombre y protecciones para distribuciones editadas; 0.8.1 muestra también esas plantillas guardadas en el selector de ⌃⌥Espacio; 0.8.2 sigue la pantalla del puntero; 0.8.3–0.8.5 dejan el mosaico con una única escritura por ventana al volver a un escritorio; 0.8.6 reduce el trabajo por cuadro en reposo (temporizador 0,25 s y una sola lista del compositor por cuadro); 0.8.7 generaliza la membresía del asentamiento a huecos en el medio o id extra provisional; 0.8.8 comparte una sola lectura nativa de pertenencia por cuadro, acota la ráfaga de lecturas incompletas y hace converger el mínimo aprendido; 0.8.9 extiende ese memo al grupo de pestañas nativa; 0.9.0 hace conmutable el lote interpolado del mosaico, dibuja el marco de reelección con esquinas suaves sobre el `visibleFrame` y suma los paneles de servicio del sistema a las flotantes permanentes; 0.9.1 usa ese mismo marco cuando el traslado no cambia de destino; 0.9.2 acorta los plazos fijos de verificación, reentrada, pausa por Space y asentamiento de saltos sin añadir sondeos; 0.9.3 agrupa ventanas del mosaico como pestañas (un hueco por tira, `tile.groups`); 0.9.4 dibuja esas tiras con icono y título por pestaña, más el símbolo de intención sobre el destino del arrastre; 0.9.5 refresca la etiqueta de Accesibilidad en cada cuadro del temporizador de Ajustes, y 0.9.6 devuelve `None` en `Updater::new()` cuando falta un objeto intermedio del framework y retiene el icono de cada tira. La verificación física en varias pantallas sigue pendiente en [VALIDATION.md](VALIDATION.md). La revisión de 0.9.6 aprobó 203 pruebas, con ocho diagnósticos/benchmarks excluidos, y la matriz robusta de 512 idas y vueltas del modelo sigue intacta. Los números describen esa revisión; no son un requisito fijo para versiones futuras. El registro de publicación y los límites físicos están en [VALIDATION.md](VALIDATION.md).

La aplicación pasó de indicador de Spaces, borde y foco a un gestor opcional de mosaicos con arrastre, proporciones personalizadas, rejilla virtual, flotantes y selector de ocho plantillas. Posteriormente se simplificaron ajustes y previews; 0.7.0 añadió la sección Atajos, prioridad opcional y traslados verificados con colocación del destino en segundo plano. [ARCHITECTURE.md](ARCHITECTURE.md) detalla los mecanismos y [NATIVE_INVARIANTS.md](NATIVE_INVARIANTS.md) explica las decisiones que evitaron regresiones.

## Entorno reproducible

Se necesita macOS, herramientas de línea de comandos de Xcode con SDK de macOS 14.2 o posterior, Rust/Cargo, Python 3 y utilidades nativas de empaquetado. El mínimo de ejecución del bundle es macOS 13; consulta `Cargo.toml` para edición y toolchain declarado. CI usa Rust estable en `macos-15`. No hay build de aplicación para Linux/Windows.

```sh
cargo build --locked
./scripts/check.sh
./scripts/bundle.sh
```

El último comando produce `dist/AMSpace.app`; integra Sparkle mediante una descarga con SHA-256 fijado. Para compilar en Apple Silicon usa estos comandos.

```sh
rustup target add aarch64-apple-darwin
./scripts/bundle.sh
```

`cargo run --locked` permite desarrollar sin el framework de actualización integrado. Para inspeccionar la integración completa usa el bundle. `scripts/make-icon.sh` genera los iconos; sus herramientas Swift no forman parte del ejecutable de la app.

La app normal toma un bloqueo de instancia en `~/Library/Application Support/io.github.amartinrojarvis.amspace/instance.lock`. Una segunda instancia puede terminar correctamente sin aparecer porque la primera sigue abierta. Sal de la app anterior antes de probar otro ejecutable; no borres el archivo del bloqueo para intentar vencer un bloqueo activo.

Accesibilidad es necesaria para controlar ventanas. Una recompilación con firma ad hoc o un cambio entre `target/`, `dist/` y Aplicaciones puede alterar el reconocimiento de TCC. Comprueba la ruta realmente ejecutada y el diagnóstico antes de atribuir un fallo al algoritmo. La app no concede permisos por sí sola. No es necesario capturar la pantalla para obtener previews.

## Mapa del código

| Archivos | Trabajo que corresponde aquí |
|---|---|
| `src/main.rs`, `src/instance.rs` | Entradas de ejecución/diagnóstico y exclusión de instancias |
| `src/ui.rs`, `src/ui_settings.rs`, `src/ui_mouse.rs`, `src/ui_diagnostics.rs`, `src/native.rs` | AppKit, ajustes, cola acotada de límites de ratón, callbacks, diagnóstico aislado y coordinación de acciones |
| `src/i18n.rs`, `src/i18n/*.rs` | Selección de idioma por proceso, catálogos estáticos y formatos español/inglés |
| `src/spaces.rs`, `src/space_switch.rs`, `src/space_style.rs` | IDs y orden nativo de Spaces, navegación por gestos y presentación del indicador |
| `src/accessibility.rs`, `src/window_server.rs`, `src/focus.rs` | Propiedad CF/AX, identidad y geometría, observadores y foco de teclado |
| `src/border.rs`, `src/bar_background.rs`, `src/model.rs` | Dibujo/oclusión del borde, fondo del widget y presentación normalizada |
| `src/tiling.rs` | Modelo de árboles y plantillas, mínimos, proporciones y serialización |
| `src/tile_manager.rs` | `Workspace`, ventanas gestionadas, reconciliación, animaciones, restauración y traslados |
| `src/smart_layout.rs`, `src/ui_smart.rs` | Recomendaciones de geometría, contadores locales opcionales, revisión y exclusiones. |
| `src/tile_mouse.rs`, `src/tile_manager/float_drop.rs`, `src/tile_picker.rs`, `src/layout_thumbnail.rs` | Intención del arrastre, zona superior flotante/mosaico, selector y simulación de plantillas |
| `src/custom_templates.rs` | Biblioteca validada de plantillas con nombre, sin IDs de ventanas ni cambios de pantalla |
| `src/tile_rules.rs` | Exclusiones por aplicación para mantener ventanas flotantes |
| `src/desktop_mode.rs` | Pausa por Mostrar escritorio/Mission Control y recuperación |
| `src/desktop_preview.rs` | Preview de geometría real con iconos, sin imágenes del contenido |
| `src/tile_hotkey.rs`, `src/shortcuts.rs` | Reservas Carbon, catálogo compatible, conflictos y tap prioritario |
| `src/window_move.rs`, `src/sky_bridge.rs` | Captura y confirmación de traslado; entrada opcional del puente SkyLight |
| `src/updater.rs` | Sparkle, búsqueda e instalación de actualizaciones |
| `src/discovery.rs` | Guía nativa de instalación/uso/privacidad y avisos no activadores; creados bajo demanda |

## Preferencias e identidades

`NSUserDefaults` del bundle usa el dominio `io.github.amartinrojarvis.amspace`. Las preferencias se consultan con `pref`/`pref_or`: una clave ausente puede tener un valor inicial distinto de cero. No normalices la ausencia convirtiéndola indiscriminadamente en cero; la edición transaccional de atajos conserva esa diferencia al revertir.

| Dato o clave | Contrato |
|---|---|
| `Workspace = (DisplayID, SpaceID)` | Un mismo Space puede abarcar varias pantallas; no lo uses como única clave del mosaico |
| `app.language` | `system` (o ausente), `es`, `en`; selección para el siguiente arranque, sin renumerar otros valores |
| PID + ID de ventana | Identidad de proceso/ventana; no es portable entre sesiones |
| Número de escritorio mostrado | Posición de los escritorios normales en Mission Control; puede cambiar |
| `tile.layout.<SpaceID>.<DisplayID>` | Plantilla por contexto; tiene prioridad sobre la clave histórica `tile.layout.<SpaceID>` |
| `tile.default.landscape`, `tile.default.portrait` | Plantillas de reserva según el área útil de destino; ausentes/ID inválido → Espiral. Solo se usan si no existe ninguna clave `tile.layout` del contexto ni histórica. Guardan IDs estables 1–8, no índices de menú; un área cuadrada usa apaisada |
| `tile.templates.v1` | Diccionario UUID → nombre/distribución con huecos ordinales; biblioteca global, aplicación a una pantalla |
| `tile.off.<SpaceID>` | Exclusión de mosaico por Space |
| `tile.grid.*` | Activación y dimensiones de la rejilla virtual |
| `tile.mods`, `tile.key`, `tile.picker.*` | Atajos históricos: conservar índices y compatibilidad |
| `shortcuts.enabled`, `shortcuts.priority` | Activación del grupo nuevo y prioridad opcional |
| `shortcuts.desktop.mods`, `shortcuts.send.mods` | Modificadores de las series 1–9; no son IDs de Space |
| `shortcuts.left.*`, `shortcuts.right.*` | Combinaciones para cambiar una ventana de pantalla |
| `shortcuts.stay` | Ausente equivale a 1: permanecer en el origen al enviar a otro escritorio |
| `tile.undo.enabled`, `tile.undo.mods`, `tile.undo.key` | Atajo opcional de Deshacer; no se registra por defecto. El historial de una operación con identidades nativas vive solo en memoria. |
| `spaceIcon.<SpaceID>` | Icono persistido por ID, no por posición visible |
| `desktopPreview.disabled` | Clave invertida: ausente permite la preview |
| `tile.animate` | Ausente equivale a 1: lote con curva quintic; 0 escribe cada destino en una sola pasada |
| `tile.resize.bounce` | 0 al faltar. 1 activa el rebote de tamaño si se permiten las animaciones y macOS no pide reducir movimiento. |
| `tile.resize.preview`, `tile.resize.live` | Controles independientes, desactivados si faltan: dibujar la guía o ajustar vecinas visibles durante el gesto. Reducir movimiento de macOS no sobrescribe `tile.animate`. |
| `tile.shake` | Clave histórica conservada: ausente equivale a 1 y habilita la zona superior flotante/mosaico; 0 la desactiva. Ya no hay detector de agitación |
| `flash` | Ausente equivale a 1: marco rojo suave de pantalla completa al reelegir el escritorio actual |
| `tile.groups` | Ausente equivale a 1: el tercio superior de un hueco agrupa la ventana arrastrada como pestaña de ese hueco |
| `activity.enabled`, `activity.allowLate` | Actividad en segundo plano desactivada de fábrica. Traslados posteriores como último recurso al activarla, con opción para limitarse a avisos. |
| `activity.style`, `activity.previewOff` | Aviso 0 apagado, 1 punto, 2 pulso y punto. La segunda clave desactiva el resaltado en la miniatura. |
| `activity.rules` | Diccionario de bundle receptor a UUID de escritorio normal o `:never:` para excluirlo de los traslados automáticos. «Automático» elimina la asignación. |
| `tile.groups.max` | Máximo de miembros por grupo; ausente equivale a 5, ajustes 2–20. Reducirlo limita admisiones futuras sin deshacer grupos |
| `tile.groups.centered` | Alineación de la tira: 0 o ausente = izquierda; 1 = centro. Otros valores se interpretan como izquierda |
| `tile.tabs.enabled` | Ausente/0: no reservar los tres atajos nuevos de pestañas; requieren Mosaico activo y sin pausa |
| `tile.tab.previous.*`, `tile.tab.next.*`, `tile.tab.detach.*` | `.key` usa índices históricos 50, 51 y 7 por defecto; `.mods` ausente = 0. Acciones 60–62, sin renumerar las anteriores |
| `help.tips` | Ausente equivale a 1: mostrar ayudas iniciales; los errores operativos no se silencian |
| `help.seen` | Máscara de ayudas ya vistas: 1 instalación, 2 activar Mosaico, 4 seleccionar pestaña |

La pausa manual de Mosaico es estado de sesión, no una preferencia: conserva modelos y geometrías originales, cancela escrituras pendientes y retira overlays. Los callbacks y atajos comprueban la pausa antes de mutar. El menú contextual conserva PID/ID/Workspace y vuelve a validar el contexto al ejecutar; AppKit debe rastrear el menú fuera del préstamo mutable de `APP`, porque despacha sus acciones en un run loop anidado.

Los IDs de pantalla actuales no son perfiles portables por UUID. Los valores persistidos de `Layout` están en `tiling.rs`: Espiral=1, Cuadrícula=2, Principal=3, División en 3=4, División en 4=5, Principal centrada=6, Centrada XL=7, Principal vertical=8. El antiguo valor 0 se interpreta como Espiral. `selection_index` es otra representación: usa las conversiones existentes.

## Localización

El idioma se resuelve antes de AppKit/Sparkle: elección explícita o primer idioma compatible de `NSLocale.preferredLanguages`, con inglés como respaldo. General guarda `app.language`; se aplica al volver a abrir. `AppleLanguages` se ajusta únicamente en el dominio volátil de argumentos del proceso, conservando sus otras claves; no se persiste ni se cambia el idioma del sistema.

Usa `i18n::tr` solo en textos estáticos propios y `tr_format!` con ambos formatos literales cuando hay valores. Los catálogos son `match` compilados y devuelven referencias estáticas: sin lectura de archivos, mapas dinámicos ni asignaciones por traducción. No traduzcas entradas arbitrarias de helpers nativos, nombres de apps, títulos de ventana ni nombres de plantillas personales. Conserva símbolos, selectores, claves, índices y serialización.

Para verificar sin modificar la app instalada ni sus preferencias:

```sh
dist/AMSpace.app/Contents/MacOS/amspace -app.language es --check-localizations
dist/AMSpace.app/Contents/MacOS/amspace -app.language en --check-localizations
```

El override de argumentos dura solo ese proceso. El bundle debe contener `es.lproj` y `en.lproj` para comprobar la elección nativa y la de Sparkle. Los avisos técnicos de consola y el contenido externo —por ejemplo, títulos o notas de una versión ya publicada— no son traducciones automáticas.

`--check-localizations` también abre las cinco páginas de Ajustes con áreas útiles de 1600 × 1200, 1280 × 740, 800 × 1400 y 1280 × 640 puntos. Comprueba la escala nativa, el uso del viewport, que el desplazamiento solo exista por desbordamiento real, que ambos extremos sean alcanzables y que los textos de Atajos no queden recortados; guarda capturas `.cache/locale-<idioma>-settings-<caso>-<página>.png`. Son ventanas AppKit propias en nivel flotante, con preferencias aisladas: no cambia resoluciones ni prueba físicamente esas pantallas.

En el dominio temporal, el diagnóstico usa el identificador de su propio proceso para verificar las sugerencias de plantilla, el apilado ambiguo, la revisión, el borrado y la exclusión en los tres modos. Para la parte de modelo ejecuta `cargo test smart_layout`.

Comprueba los 18 destinos del menú «Ir a…» con acciones nativas, el aspecto claro en la configuración vertical y cuatro cambios de tamaño consecutivos sobre un mismo panel. Verifica la conservación de la sección, el número de controles y la respuesta de la muestra del borde al deslizador. También comprueba que los controles de escenas se vean al abrir Mosaico, sin desplazarse, y usa la selección de la barra lateral AppKit para verificar que activa la página y el título correctos.

## Diagnósticos versionados y efectos

Entrada reproducible sobre un bundle ya compilado:

```sh
./scripts/e2e.sh dist/AMSpace.app/Contents/MacOS/amspace
# Opt-in: app normal cerrada, AX y al menos dos escritorios reales.
./scripts/e2e.sh dist/AMSpace.app/Contents/MacOS/amspace --with-space-transfers
```

Necesita macOS, sesión gráfica y Python 3 estándar. El modo predeterminado recorre controles y overlays, Ajustes, ayuda y avisos en claro/oscuro en español e inglés, cierre y arrastres, foco entre grupos, oclusión con flotantes, observadores, redimensionado, escenas y veinte ciclos de atajos. No cierra la app instalada ni inyecta entrada global. Cada diagnóstico tiene 180 s de plazo y un grupo de procesos propio; al expirar o terminar se retiran solo sus procesos/fixtures. Continúa tras un fallo y devuelve salida no cero si cualquier caso falla.

Cada ejecución crea `.cache/e2e-<fecha>-<sufijo>/`: logs por caso, `report.txt`, `report.json` y capturas exclusivamente de sus paneles en `captures/`. Registra versión/build, SHA-256, arquitecturas y macOS; no guarda snapshots ni valores de preferencias. Compara todo el dominio persistente antes/después sin excepciones y falla si cambia una clave. No restablece preferencias ni TCC. El opt-in rechaza comenzar si detecta la app abierta; cambia Spaces e inyecta entrada sobre fixtures, por lo que un aborto forzado puede impedir restaurar el escritorio/cursor. No acredita otros equipos, monitores físicos, documentos reales con avisos de guardar ni prioridad absoluta del teclado.


Desde la compilación 163, la batería añade la recuperación del mosaico al reiniciar. Con `--with-space-transfers` prueba también las pestañas con eventos reales y el envío por el Dock en macOS 27.3 o posterior. En versiones anteriores de macOS usa el puente de traslado silencioso. Para la vía del Dock se necesitan los atajos correspondientes de Mission Control. Solo se debe ejecutar esta variante con el Mac libre.

Compila antes de usarlos. Si no se reconoce un diagnóstico `--check-…`, la aplicación sale con código 2 para evitar abrir una sesión de Mosaico por error. Los flags se procesan antes del bloqueo de instancia normal; que exista una app abierta no los impide ejecutar. Cierra la app normal durante fixtures de traslado para que no intente gestionar sus ventanas temporales.

| Comando | Efectos y condiciones |
|---|---|
| `target/debug/amspace --diagnose` | Lee permisos, Spaces, ventanas y geometría; no solicita un traslado. Requiere sesión gráfica para datos útiles |
| `target/debug/amspace --check-system-panels` | Instancia aislada con dos paneles AppKit transparentes que no toman foco. Simula cinco propietarios, entrega una pausa y una salida de autenticación y comprueba la retirada de los paneles y la cancelación del foco pendiente. No solicita credenciales ni activa un diálogo de macOS. |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-tab-focus --sheet-fixture` | Con AX y escritorio libre. Antes de probar los dos grupos de pestañas, activa una ventana desechable y le adjunta una hoja AppKit vacía. Comprueba el foco y si la ventana admite el cursor antes, durante y después. No abre la App Store ni invoca Touch ID. |
| `target/debug/amspace --check-border` | Dibuja el borde real sobre una ventana desechable de la pantalla principal colocada bajo un panel que deja pasar clics. Comprueba que ambos están en el orden esperado, que el borde está encajado y que no toma foco; captura solo el borde en `.cache/border-under-overlay.png`. No inyecta entrada ni mueve ventanas ajenas. |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-window-motion --bounce-fixture` y `--check-tiling-interaction --bounce-fixture` | Con AX y escritorio libre, activa el rebote solo para el proceso de prueba. Mide el retroceso en WindowServer y comprueba la vuelta al tamaño final. En los divisores verifica que solo se anime la ventana agarrada y que se respete Reducir movimiento. |
| `cargo test --release measure_placement_lookup -- --ignored --nocapture` | Microprueba en memoria. Compara mediana de siete lotes de 10.000 iteraciones con las mismas filas y consultas. Excluye IPC y composición. |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-window-motion --reentry-fixture` | Requiere Accesibilidad, el Mac libre, AMSpace normal cerrado y dos escritorios normales contiguos en la pantalla principal. Cambia al escritorio vecino y vuelve. Prepara tres ventanas elevadas de un proceso desechable y minimiza una. El inventario se limita al PID de prueba y funciona en modo de lectura. Falla al detectar una propuesta de recolocación, un cambio del reparto o de los marcos, o un temporizador pendiente al terminar. Comprueba también un origen obsoleto simulado con destino nativo real y la readmisión de la ventana al restaurarla. No está incluido en la batería sin cambios de Space. |
| `target/release/amspace --check-window-motion` | Mueve una ventana, redimensiona otra y hace ambas cosas con una tercera, en un proceso AppKit desechable y sin inyectar entrada. Exige AX y un escritorio visible. Comprueba geometría intermedia de cada una en WindowServer y destino final por AX y WindowServer. Informa tiempo de trabajo por paso del diagnóstico, no FPS del compositor ni consumo global. |
| `target/debug/amspace --check-first-drag --isolated-first-drag` | El modo predeterminado de `scripts/e2e.sh` comprueba también que las tres guías aparezcan aunque solo llegue el aviso de geometría del destinatario, con el punto de prueba inyectado localmente y sin publicar eventos globales. Usa tres ventanas elevadas del proceso hijo. El primer inventario de lectura solo admite las filas visibles de ese PID y nivel. Comprueba los tres IDs y repite la captura con un inventario previo sin aviso de creación, con y sin fila de Quartz registrada, con una animación o un lote de colocación pendientes. Verifica las guías de apilar, intercambiar y hacer flotante en un mismo gesto. El filtrado de ventanas de nivel normal se prueba aparte. |
| `target/debug/amspace --check-first-drag` | Con la app normal cerrada para que no gestione el fixture. Crea tres ventanas normales desechables, parte sin inventario y entrega una única pulsación con PID, ID y marco nativos. Comprueba en AppKit las propuestas de apilar e intercambiar antes de soltar. El inventario inicial es de lectura; solo se mueve el fixture. Cancela el gesto sin aplicar el reparto al escritorio del usuario. Requiere AX y escritorio normal. |
| `python3 scripts/check-background-open.py` | Compila y abre una app temporal sin interfaz. Comprueba que se lanza aunque falte el receptor, no se identifique el origen o se haya cerrado el canal. Con `--source-pid PID` de una aplicación normal con ventanas en un único escritorio también verifica el datagrama y la apertura sin respuesta del receptor. Consulta solo metadatos de origen. |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-background-activity` | Requiere Accesibilidad y dos escritorios normales en una pantalla visible. Un proceso AppKit desechable crea una ventana elevada tras registrar el observador. Se verifica la identidad recibida por AX y se mueve solo esa ventana a un escritorio oculto con destino explícito y preferencias aisladas. Confirma la llegada sin cambiar de escritorio ni colocar ventanas de terceros. |
| `target/release/amspace --check-tiling-interaction` | Cuatro ventanas AppKit desechables de otro PID. En las ocho plantillas fuerza que la cuarta se quede sin hueco por sus mínimos y comprueba la zona superior, la cancelación, la pulsación directa, tardía o sin destinatario y la geometría de las otras tres. Comprueba mitades y tercios en ambos ejes y bordes, captura a 14 pt, retención, cesión, salida y reentrada. Lee la posición del borde físico en WindowServer durante el rebote de entrada y salida, verifica que el filamento siga fijo en la muesca y detrás de la ventana, comprueba el destello, Reducir movimiento e imán desactivado, y confirma los marcos finales por AX y WindowServer. `AMSPACE_MAGNET_CAPTURE=1` guarda solo los paneles propios en `.cache/magnetic-glow-{v,h}.png`. Simula muestras del gesto, sin inyectar eventos globales ni modificar ventanas de trabajo. |
| `target/release/amspace --check-tiling-observers` | Con AX y Borde apagado: renombra, redimensiona, minimiza, restaura y crea ventanas en un proceso AppKit desechable. Exige el aviso real del propietario correspondiente; no impone que todas las apps implementen esas notificaciones. |
| `--check-tiling-observers` (recuperación) | Bloquea tres veces durante 700 ms el hilo de AppKit de un proceso desechable. Comprueba el inventario nuevo, la lectura de tres ventanas conocidas y la verificación de tres destinos sin moverlas. Exige una espera por pasada, dos lecturas aplazadas, recuperación, títulos conservados y ausencia de mínimos aprendidos. Fuerza un fallo de instalación del observador, avanza el plazo de prueba y registra el observador real sin otro aviso de ciclo de vida. Tras el aviso de creación, exige que el inventario completo incluya el ID exacto comunicado por AppKit y los tres anteriores en un máximo de dos segundos. |
| `AMSPACE_BENCH_AX_SCAN=1 dist/AMSpace.app/Contents/MacOS/amspace --check-tiling-observers` | Añade 31 rondas con el proceso disponible y alterna el orden de las dos mediciones. `known` lee los marcos de las tres ventanas conocidas. `discovery` pide un inventario y comprueba la admisión y geometría de las tres. Informa mediana y p95 en µs por operación completa, aparte de los tiempos con el proceso bloqueado. |
| `target/debug/amspace --check-transfer-preflight` | Con AX y una ventana normal visible, planifica en frío los envíos a los demás escritorios de su pantalla y a las pantallas laterales disponibles. Contrasta las áreas AX, el monitor receptor y la ausencia de colocaciones ocultas entre monitores. Solo lectura, con Mosaico habilitado en un dominio aislado. Solo cubre los destinos que informa en la salida |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-monitor-transfer` | Interactivo. Requiere el equipo libre, AMSpace habitual cerrado, AX y dos pantallas laterales con escritorios visibles normales. Activa una ventana desechable de otro proceso en la principal, exige su PID e ID y prueba ida y vuelta con el coordinador de teclado. Contrasta el marco por AX y WindowServer y los Spaces visibles. Usa un dominio aislado con Mosaico desactivado. No inyecta teclas ni mueve el puntero |
| `--check-monitor-transfer --wide-fixture` | Mismas condiciones y una pantalla lateral más estrecha. Exige que el viaje de ida reduzca el ancho y la vuelta restaure exactamente el marco original. |
| `--check-layout-restart` | Con AX, recompone el mosaico de tres ventanas elevadas y desordenadas del proceso de prueba en cada pantalla disponible. Comprueba marcos y orden con las divisiones normales y con una modificada. No reinicia la aplicación instalada ni cambia de escritorio. |
| `--check-layout-restart --tiled-monitor-fixture` | Interactivo. Requiere el equipo libre, AX y dos pantallas laterales con escritorios visibles normales. Activa una de las ventanas de prueba y la envía al mosaico de la otra pantalla. Comprueba orden y marcos con dos y tres ventanas en total. El inventario se limita al PID y nivel del proceso de prueba. |
| `target/debug/amspace --check-priority-shortcuts` | Instala y retira veinte taps. Con una reserva Carbon real envía eventos **solo al destino de eventos del propio diagnóstico**: comprueba entrega al pulsar, repetición y liberación. Sin inyección global ni acciones en otras apps. No comprueba prioridad absoluta, latencia del teclado físico ni navegación real entre Spaces. |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-manual-transfer --dock-fixture` | En 27.3 o posterior, prueba el traslado por ID con una ventana desechable y AMSpace habitual cerrado. Puede activar una ventana y cambiar de escritorio. Requiere AX, dos escritorios normales, los atajos activos de Mission Control y el equipo libre. Comprueba en cada tick que no se muevan el cursor ni los botones. Admite `--custom-title-fixture`, `--follow-fixture` y `--smooth-fixture`. |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-manual-transfer` | Diagnóstico del arrastre anterior, fuera del flujo de atajos. Interactivo con AX en 27.3. Activa una ventana desechable y usa el ratón y Control + flechas para el envío real. No tocar el equipo mientras se ejecuta. Comprueba marco, botón, cursor, pertenencia, regreso y liberación de Control. Usa los escritorios de la pantalla principal aunque el cursor esté en otra. `--corner-fixture` coloca la ventana en el cuarto superior derecho del mosaico. `--custom-title-fixture` usa esa geometría con una barra que solo habilita el arrastre al recibir el movimiento previo del puntero. `--left-fixture` elige el vecino izquierdo, `--follow-fixture` prueba seguir y luego vuelve, `--cancel-fixture` cancela tras la pulsación. `--stationary-fixture` deshabilita el movimiento de la ventana y comprueba que se agota el gesto sin enviar una flecha. Combinado con `--cancel-fixture` cancela justo al prolongar el gesto y verifica el puntero y el botón. |
| `target/debug/amspace --check-space-transfer` | Requiere el puente silencioso anterior a 27.3. Crea otro proceso con ventana temporal, la envía a los demás escritorios y de vuelta, y verifica geometría oculta. Necesita AX y al menos dos escritorios. Modifica la ventana fixture, no documentos del usuario |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-tab-groups` | Con la app normal cerrada y AX autorizado: crea tres ventanas desechables en otro proceso, agrupa mediante la propuesta de producción, comprueba geometría y ejecuta 40 selecciones AppKit. Arrastra una pestaña con CGEvents, comprueba su separación y geometría AX, vuelve a agrupar y pulsa la × de la activa para verificar cierre nativo, promoción, recuperación del alto y retirada del overlay. Solo mueve/activa/cierra fixtures, restaura el cursor y no toca preferencias. No sustituye una prueba de documentos sin guardar, arrastre físico ni varios monitores |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-work-scenes` | Requiere AX y ejecutable dentro del bundle. Usa ventanas desechables de un proceso hijo, preferencias aisladas y un destino desconectado simulado. Ejercita tarjeta AppKit, aviso previo, editor de atajos y evento Carbon local, marcos persistidos sin IDs en memoria, flotantes y grupos de AMSpace, carga parcial y revisión sin escrituras. Captura solo sus paneles en `.cache/work-scenes-{picker,plan,review}.png`. No inyecta teclado global ni cambia de escritorio. |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-tab-transfer` | Con AX autorizado y dos pantallas con escritorios visibles normales: arrastra pestañas activas e inactivas de ventanas AppKit desechables entre mosaicos y contrasta pertenencia nativa, geometría AX/WindowServer, apilado, ⌥, cancelación y soltada fuera de zona. No inyecta entrada global ni opera sobre ventanas del usuario |
| `dist/AMSpace.app/Contents/MacOS/amspace --check-tab-close` | Con AX autorizado, crea tres ventanas desechables de nivel flotante en otro proceso, fuera de los candidatos del mosaico instalado. Recorre las ocho plantillas con animaciones activadas/desactivadas, pans AppKit reales de activa/inactiva, reordenar, separar, Hacer flotante y volver al tile; verifica geometría AX, reentrada, ráfagas, punto final, cancelación/caducidad, pausa, preferencia desactivada y control retirado. Después prueba × real, veto, minimización/ocultación, cierre con `NSWindow` retenida y reconciliación nativa. Restaura foco y destruye solo fixtures/suites. No requiere cerrar AMSpace; no inyecta entrada global ni simula todos los avisos de guardar. Captura `.cache/e2e-tab-float-preview.png` |
| `target/debug/amspace --check-tab-controls` | Abre tiras propias y envía eventos locales a AppKit: clic, temblor de 1 pt, arrastre/cancelación, selección posterior y las tres × sin acciones cruzadas. Comprueba hover, reutilización de controles/badges, plantilla personal con grupo/rejilla y una biblioteca de 64 guardadas más ocho integradas. Fuerza 12.000 solicitudes en 16 reentradas para comprobar entregas pendientes. Renderiza Mosaico y desactiva/reactiva la zona superior en preferencias aisladas, sin arrancar un reloj de mosaico deshabilitado. Elimina las suites al terminar. No necesita AX, no inyecta entrada global ni mueve ventanas ajenas. Capturas `.cache/tab-controls.png`, `.cache/tab-presentation.png`, `.cache/picker-grouped-preview.png`, `.cache/picker-full-library.png` y `.cache/float-drop-settings.png`. `AMSPACE_TAB_IDLE_SECONDS=30` mantiene la tira visible 30 s (máximo 60) para muestrear CPU/RSS con `benchmark.py`; la espera nativa bloqueante solo pertenece al diagnóstico |
| `dist/AMSpace.app/Contents/MacOS/amspace -app.language en --check-localizations` | Renderiza las cinco páginas de Ajustes, tres de ayuda, feedback y Acerca de; captura solo ventanas propias en `.cache/locale-en-*.png`. Comprueba idioma nativo/Sparkle y selección diferida en suite aislada. Con `es` recorre español. No registra atajos ni mueve ventanas ajenas; puede llevar sus paneles al frente |
| `target/debug/amspace --check-settings-colors` | En Ajustes desechables elige el naranja histórico y colores personalizados en ambos controles. Comprueba el color de la capa real del widget, los índices heredados, «Sin color», apertura sin editar, reentrada y reapertura. Envía clics locales y acciones de menú AppKit; usa una suite aislada y captura solo Ajustes y su editor en `.cache/settings-colors{,-presets}.png`. |
| `target/debug/amspace --check-settings-space` | Prueba el menú nativo con clic derecho y Control-clic locales. Requiere dos escritorios en la pantalla del puntero y el puente de traslado silencioso. Comprueba que Ajustes regrese del escritorio oculto, conserve su pestaña y reciba el teclado sin activar AMSpace ni cambiar de Space. Si falta el puente, termina sin navegar. |
| `--check-settings-space --switch-fixture` | Interactivo. Con el Mac libre, visita un escritorio contiguo, deja allí el panel desechable y vuelve al origen antes de probar el menú. Esta preparación sí cambia de escritorio y requiere poder enviar el gesto de navegación. |
| `target/debug/amspace -app.language es --check-notice` | Presenta los cuatro tipos de aviso en claro y oscuro. Verifica el clic en **×**, el arrastre hacia arriba, la cancelación de gestos cortos o en otra dirección y el reemplazo de un aviso durante el arrastre. Comprueba que el panel se reutiliza, nunca recibe el foco y conserva la caducidad existente ante ráfagas y reentrada. Inyecta solo eventos AppKit locales al panel de prueba; `notice-*.png` captura esos paneles. El E2E repite el caso en inglés. |
| `target/debug/amspace --render-desktop-previews` | Lee geometría/iconos y escribe `.cache/desktop-preview-<SpaceID>.png`. Crea `.cache/` antes; no captura contenido de las ventanas |
| `python3 scripts/benchmark.py <PID> --seconds 20` | Mide CPU-segundos, porcentaje de un núcleo y RSS. En Darwin informa también de la huella física en MiB, su variación y los despertares de paquete y por interrupción si el proceso es accesible; no mide energía ni presenta un contador ausente como cero. |
| `python3 scripts/benchmark.py <PID> --workday` | Muestra de ocho horas de solo lectura: un muestreo nativo por minuto, RSS y huella física con valores iniciales, finales, extremos y mediana, CPU y despertares. Rechaza PID sustituido o inaccesible. No inicia AMSpace, no interactúa con documentos y no convierte tiempo de sueño en horas de uso activo. |
| `AMSPACE_TRACE_TILING=1 target/release/amspace --check-window-motion 2>motion.log` · `python3 scripts/compare-tiling.py trace motion.log` | El primer comando opera **solo sobre el fixture** descrito arriba. La salida indica las etapas disponibles en este escenario; no hay origen físico ni se imputa un intervalo cero. El resumen separa procedencia, tamaño de muestra, descartes, p50/p95/p99 y lecturas/IPC. El diagnóstico no convierte un marco WS en un píxel presentado. |
| `python3 scripts/compare-tiling.py pairs --aa a1.json a2.json --ab ref.json cand.json` | Analiza JSON locales; repetir `--aa` y `--ab` por cada par de sesiones equivalentes (mínimo cinco de cada, 120 s en reposo). En un par B/A pasar siempre primero el fichero de la **referencia**. Informa incertidumbre cuando el ruido A/A excede el margen. Para `--mode gesture` se requieren `gestures` (≥200 por sesión) y `cpu_seconds_all_processes_per_gesture` del conjunto AMSpace + WindowServer + fixture, no el porcentaje de un único PID. Energía y presentación física se validan aparte. |
| `cargo test --locked --release benchmark_transfer_identity -- --ignored --nocapture` | Solo lectura en una sesión gráfica estable. Compara 51 pares alternos de consultas de propiedad por inventario completo y por ID nativo, con una ventana visible y otra fuera de pantalla cuando están disponibles. Informa la mediana y el percentil 95 en nanosegundos. La desaparición de la ventana invalida la medición |
| `cargo test --locked --release benchmark_first_drop_solution -- --ignored --nocapture` | Mide el primer cálculo de intercambio, apilado y rechazo por mínimo en el mismo escritorio de cinco ventanas de modelo. Conserva el contexto, vacía solo la caché de propuestas y da la mediana de siete lotes de 4.000 cálculos. No abre ventanas ni mide latencia física o batería. |
| `cargo test --locked --release benchmark_layout_scan -- --ignored --nocapture` | Mide en nanosegundos el cálculo de marcos físicos y la reconciliación de un escritorio estable con 5 a 64 ventanas de modelo. Incluye una distribución editada con inventario en orden inverso, pantallas verticales, rejilla y mínimos. Mediana de siete lotes de 16.000 dividido entre el número de ventanas, redondeando hacia abajo. No abre ventanas ni ejecuta AX. Para comparar, alterna el orden de las dos compilaciones y evita otros trabajos intensivos. |
| `AMSPACE_BENCH_PID=$(pgrep -x Finder) cargo test --release benchmark_window_geometry -- --ignored --nocapture` | Compara lecturas AX individuales y agrupadas sobre la misma ventana, sin moverla ni activarla. Requiere permiso AX y una ventana estable que no esté minimizada ni a pantalla completa. Informa latencia por lectura, no CPU o RSS del proceso. |

Las trazas incluyen **origen → guía**, **origen → todos confirmados** y **guía → todos confirmados** cuando constan ambos extremos. Las muestras sin confirmación u origen se contabilizan aparte; no se comparan atajos contra arrastres como si fueran la misma entrada.

En macOS 27.3 se omite explícitamente la preparación silenciosa de una ventana oculta en el diagnóstico de escenas. Con dos pantallas que muestran escritorios normales, `--check-work-scenes` crea tres ventanas propias en la principal del sistema y dos de la misma app en la secundaria. La primera fase comprueba que solo se guardan las tres de la principal, que una ausencia no se rellena con una secundaria y que aplicar o interrumpir la escena conserva marco, Space y visibilidad de las excluidas. No navega a otro escritorio.

`./scripts/check-scene-launch.sh [ruta/al/binario]` amplía el diagnóstico con Launch Services. Registra una app desechable en `~/Applications` y la retira al terminar. Verifica cancelación, tres ventanas escalonadas (dos de igual título), recuperación de ventanas ocultas o minimizadas, dos aperturas sucesivas sin reemplazar la instancia y un guardado/restauración tras cambiar títulos y geometría. No requiere cerrar la app habitual.

El diagnóstico de escenas también comprueba el aviso antes de minimizar, que el nuevo reparto no agrupe ventanas independientes, el orden de tres pestañas de AMSpace con la central activa por AX y WindowServer, la recuperación desde el Dock sin cambiar el marco, una pantalla guardada vacía y el aislamiento entre pantallas.

Para un fallo de carga, usa `log show --last 10m --predicate 'process == "amspace" AND eventMessage BEGINSWITH "scene restore:"'`. El registro separa navegación, apertura, colocación y recuperación sin incluir nombres de escenas, títulos de documentos ni IDs de ventana. La recuperación solo cubre efectos verificables de la colocación: no cierra apps ni documentos abiertos durante la preparación ni vuelve a cambiar de escritorio automáticamente.

`--check-tab-close` también comprueba la continuidad de los controles: doce reconciliaciones de tres ventanas sin cambios deben conservar el botón que recibe el siguiente gesto. Tras cambiar el título de una de las ventanas del fixture, el botón debe mostrar el título nuevo.

El cierre comprueba además un botón deshabilitado, la ruta de menú y un delegado AppKit que retrasa la respuesta después de recibir ×. No se muestra un rechazo por la respuesta incierta; el compositor y AX deben confirmar después la retirada real. La prueba toma todas las áreas visibles para validar el arrastre, pero solo gestiona las ventanas del fixture.

`--check-tab-focus` usa cuatro ventanas flotantes desechables de un mismo proceso, repartidas en dos grupos. Entrega la acción de un botón AppKit por el controlador real con un objetivo previo del puntero en el otro grupo. Comprueba el PID activo, el ID con foco de teclado por AX y que el otro grupo conserva su pestaña activa. No requiere cerrar AMSpace ni cambia sus preferencias.

Los diagnósticos de primer arrastre aislado y apilado comprueban también **Apilar con…**. El primero ejecuta la acción AppKit con ventanas desechables, simula la pérdida de foco y descarta destinos flotantes o un menú obsoleto. El segundo comprueba el foco real y confirma con AX y WindowServer los tres marcos tras agrupar dos ventanas de procesos distintos.

`--check-tab-stacking` crea dos grupos de ventanas físicamente superpuestas de dos procesos desechables. La app seleccionada tiene una pestaña oculta en cada grupo. WindowServer confirma que solo sube la elegida y que la activa del otro grupo sigue cubriendo a su compañera. También comprueba el PID de primer plano y el foco AX. No requiere cerrar AMSpace.

`--check-floating-tabs` comprueba orden, foco y detección del ratón al cubrir una tira con otra ventana. `--check-floating-transfer` envía una ventana temporal de tamaño fijo a otro escritorio de la misma pantalla. Añade `--resizable-float` para una ventana redimensionable marcada como flotante en Mosaico. Ambas tienen nivel normal en WindowServer. En 27.3 y posteriores el Dock cambia temporalmente de escritorio sin mover el ratón. Requiere el Mac libre, Accesibilidad, dos escritorios y los atajos de Mission Control. Se valida el PID y el ID antes del envío y se comprueba que al terminar se conservan marco, estado flotante y escritorio de origen visible.

`--space-transfer-fixture` y `--tab-group-fixture` son entradas internas de diagnósticos, no segundas apps de uso diario. Las pruebas ignoradas del código incluyen diagnósticos interactivos y benchmarks; lee su atributo `#[ignore]` y su implementación antes de ejecutar una concreta.

El diagnóstico de controles también recorre las zonas de soltado: agrupación, intercambio, grupo no disponible y hueco compacto. Comprueba que el panel ignora el ratón y que moverlo o cruzar el separador reutiliza sus vistas mientras cambia el resaltado. Guarda `.cache/drop-zones-group.png`, `.cache/drop-zones-swap.png`, `.cache/drop-zones-unavailable.png` y `.cache/drop-zones-compact.png`.

El diagnóstico de controles también fuerza recuperación tras una autorización AX ya vigente pero todavía no recordada, cancelación del seguimiento temporal, pausa y callbacks de sueño/despertar recibidos durante reentrada. No modifica TCC ni equivale a conceder permisos o dormir físicamente el Mac. Los pans locales comprueban mano cerrada/restauración del cursor y capturan los modificadores de cada evento antes de reentrar. El workflow de cierre recorre además «Colocar en…» en todos los huecos finales de las ocho plantillas, rechaza menús con modelo/área obsoletos, alterna ⌥ entre hover y soltado y verifica motivos de capacidad/mínimos en paneles nativos. Añade capturas `e2e-tab-placement-menu.png`, `e2e-tab-rejected-minimum.png`, `e2e-native-rejected-full.png` y `e2e-native-rejected-minimum.png`. Los eventos CGEvent de destinatario se crean sin publicarlos globalmente; el escenario tardío mueve solo el fixture antes de entregar el down y termina sin movimiento posterior.


El mismo diagnóstico comprueba el marcador de reordenación, los destinos inicial/final y la conversión con un `NSClipView` desplazado. Cambia 20 veces el contexto de Space entregado al gestor y comprueba en paneles AppKit que la tira saliente se oculta y vuelve sin reconstruir controles. Con dos grupos en el mismo hueco, comprueba que no coincidan ambas tiras en pantalla. Capturas `.cache/tab-reorder.png` y `.cache/tab-space-resident.png`. No cambia físicamente de escritorio: no acredita la animación del compositor ni varios monitores.

También oculta el panel y prueba la restauración autorizada al salir de presentación, antes de reconciliar AX y con la barrera geométrica todavía activa. Rechaza restauraciones de otro Space, área cambiada, presentación activa o grupo eliminado; el aviso de Space por sí solo no anula una pausa manual. Informa del tiempo de esa llamada concreta, no del tiempo completo de cambio de escritorio o arranque. Captura `.cache/tab-space-restored.png`.

La zona superior se comprueba en un panel propio: ambas acciones en reposo/resaltadas, sin capturar ratón ni convertirse en ventana clave, reutilización de panel/contenido al moverlo o cambiar estado y retirada al cancelar. Capturas `.cache/float-drop-idle.png`, `.cache/float-drop-active.png`, `.cache/tile-drop-idle.png` y `.cache/tile-drop-active.png`. No se recolocan ventanas de otras aplicaciones; esta prueba visual no acredita el arrastre físico completo.

La página de Ajustes utiliza `screencapture -l` con el número de su panel desechable: `cacheDisplay` puede omitir texto y controles compuestos por AppKit. No se captura el escritorio ni una ventana ajena. Si macOS rechaza esa captura, el diagnóstico comunica el error y no presenta una imagen parcial como verificación visual.

Trazas optativas disponibles: `AMSPACE_TRACE_SPACES`, `AMSPACE_TRACE_FOCUS`, `AMSPACE_TRACE_TILING` y `AMSPACE_TRACE_TRANSFERS`. Por ejemplo, con la instancia normal cerrada:
`AMSPACE_TRACE_TILING=1` reserva un búfer acotado hasta salir y registra etapas monotónicas, no títulos, teclas ni posiciones. El antiguo volcado textual de marcos/identidades está separado en `AMSPACE_DEBUG_TILE_GEOMETRY`; no utilizarlo al medir latencia. Para medir coste por gesto, `scripts/benchmark.py` admite `--window-server PID --fixture PID --gestures N`: pasar los PID verificados y el número de gestos completos registrado por la prueba durante ese intervalo. Una lectura denegada impide calcular el coste conjunto; nunca sustituirla por cero.

```sh
AMSPACE_TRACE_TRANSFERS=1 target/debug/amspace --check-space-transfer
```

Las trazas ayudan con IDs y estado de las operaciones; no añadas registro de teclas arbitrarias, títulos ni contenido. No publiques logs de una sesión sin revisar los metadatos que incluyen.

Si el fallo solo aparece tras horas de uso, copia el informe desde **Ajustes → General → Copiar diagnóstico** antes de reiniciar. Registra las barreras activas (`reentry`, `quiet`), los recuentos de ventanas, escritorios, animaciones y verificaciones, y las ventanas visibles conocidas que quedan fuera del mosaico. El informe indica también los procesos y ventanas observados por AX, altas pendientes, respaldo de cobertura, temporizador de foco y contadores de fallos de transporte y consultas de geometría aplazadas durante la sesión. Una ventana fuera del mosaico con `floating=false` no se ha marcado explícitamente como flotante; consulta su escritorio y los demás campos antes de atribuirlo a falta de capacidad.

### Siguientes mejoras del motor, por prioridad

1. **Medir la espera de extremo a extremo.** El descubrimiento, la geometría y la verificación ya comparten la espera por PID tras un fallo de transporte. Medir p95/p99 desde el evento hasta la guía y la confirmación, por separado para tecla y ratón. Si la espera está en la enumeración AX de otros propietarios, repartir solo esa exploración no interactiva entre turnos, por PID. Dar prioridad a la ventana que el usuario está manipulando, descartar generaciones antiguas al cambiar de Space y mantener indivisibles la validación y la escritura. Probar con un propietario deliberadamente lento y otro sano.
2. **Explicar por qué no entra una ventana.** Ampliar «Copiar diagnóstico» con la última etapa verificable de la ventana seleccionada: visible en WindowServer, pendiente de AX, Space distinto, flotante explícita o tamaño mínimo incompatible. No deducir «flotante» de la ausencia de respuesta. Consultar a petición, sin títulos, registro continuo ni sondeo nuevo.
3. **Proteger el presupuesto de recursos entre versiones.** Antes de atribuir una mejora a batería o fluidez física, comparar A/A y A/B en un Air desconectado con el mismo brillo, apps y pantallas; reposo, ráfagas de teclado y arrastre con 5, 30 y 80 ventanas. Comparar CPU conjunta con WindowServer, despertares y colas p95/p99; contrastar el RSS tras ocho horas y el consumo energético con una herramienta de energía. No sustituir esos resultados por un microbenchmark del solver.

## Matriz de comprobación para cambios de ventanas

Selecciona casos relacionados con el cambio; no conviertas cada edición en una prueba física de todo el producto.

| Dimensión | Casos relevantes |
|---|---|
| Escritorios | Origen/destino 1, 2 y 3; destino vacío, ocupado, visitado o sin caché; reordenar, borrar y crear Spaces; fullscreen intercalado |
| Pantallas | Una, dos o tres; Spaces independientes y compartidos; principal/secundaria; a izquierda/derecha/arriba/abajo, coordenadas negativas y escalas distintas |
| Geometría | Horizontal y vertical; rotación, cambio de área útil, escala o desconexión durante una operación |
| Layout | Las ocho plantillas, rejilla activa/inactiva, divisiones editadas, mínimos imposibles, más o menos ventanas que el ejemplo |
| Ventanas | Flotante, exclusión por app, mosaico desactivado en destino, pestañas nativas, cierre/minimizado/modal durante el traslado |
| Entrada y ciclo de vida | Clic y atajo, permanecer/seguir, acciones rápidas, ratón pulsado, tap desactivado, entrada segura, pérdida de AX, dormir/despertar y Mostrar escritorio |
| Resultado | Pertenencia única, origen liberado tras confirmar, destino preparado sin activarlo, otros escritorios intactos y ninguna escritura diferida al destino anterior |

Ejecuta `./scripts/check.sh` para código. La prueba `keyboard_round_trips_cross_all_template_pairs_spaces_and_orientations` cubre la matriz de commits del modelo; las pruebas de topología están en `window_move.rs`. Usa `rg` para localizar regresiones de pestañas, oclusión, reentrada, mínimos y gestos antes de crear otra prueba equivalente.

Si un caso necesita hardware no disponible, indícalo. Un resultado correcto del modelo no confirma el compositor, los controladores, una renovación de TCC ni una instalación física por Sparkle.

### Envío por teclado desde la app instalada

Esta regresión comprueba el agarre de una barra con texto y el regreso al origen después de dos envíos al mismo destino. Requiere una sesión interactiva, dos escritorios normales en la misma pantalla y el modo de permanecer en el origen. El traslado puede cambiar el mosaico. Usa ventanas desechables y conserva la configuración del usuario.

1. Abre AMSpace desde Aplicaciones. Comprueba con `pgrep -lf 'Contents/MacOS/amspace$'` que solo está esa instancia. En **Ajustes → General → Copiar diagnóstico** anota versión, `Accessibility (app)`, estado de los atajos y contadores de envío. Si falta el permiso, resuélvelo antes de probar. El proceso de terminal puede tener permisos distintos.
2. Prepara dos ventanas en blanco del mismo proceso. Para reproducir la barra que fallaba en 1.2.5, ejecuta este ejemplo con Brave instalado y espera a que abra la primera ventana antes de lanzar la segunda. Los ajustes del perfil temporal solo sirven para reproducir esa geometría.

```sh
perfil=$(mktemp -d /tmp/amspace-title.XXXXXX) &&
  mkdir "$perfil/Default" &&
  printf '%s\n' '{"brave":{"tabs":{"vertical_tabs_enabled":true,"vertical_tabs_show_title_on_window":true}}}' > "$perfil/Default/Preferences"
brave="/Applications/Brave Browser.app/Contents/MacOS/Brave Browser"
"$brave" --no-first-run --no-default-browser-check --disable-sync \
  --user-data-dir="${perfil:?}" --new-window about:blank &
pid_prueba=$!
echo "PID $pid_prueba · perfil $perfil"
# Cuando aparezca la primera ventana
"$brave" --no-first-run --no-default-browser-check --disable-sync \
  --user-data-dir="${perfil:?}" --new-window about:blank
```

3. En la misma terminal, consulta las dos ventanas antes de enviar y después de cada regreso. Comprueba que coinciden el PID y los dos ID. Si faltan datos de AX o `space=None`, el resultado queda sin verificar.

```sh
/Applications/AMSpace.app/Contents/MacOS/amspace --diagnose |
  awk -v pid="$pid_prueba" '
    /^Visible desktops:/ {print}
    /^App / {propia = ($NF == "pid=" pid)}
    propia && /^  Window / {print}'
```

4. Con ambas ventanas en el mismo escritorio, enfoca la primera y pulsa el atajo configurado hacia otro escritorio normal (por ejemplo ⌃⌘3). Mantén los modificadores medio segundo. Espera al regreso y comprueba que solo cambió de Space el ID seleccionado. Envía la segunda al mismo destino. Tras el regreso, ambos ID deben seguir juntos en el destino. Contrasta el ID nativo con `destino=(pantalla, space)` del diagnóstico de la app. El número de la tecla es la posición del escritorio.
5. Comprueba que aumentó `delivered` en dos, que cada envío obtuvo `Arrived`, que las pantallas volvieron a sus escritorios iniciales y que el cursor siguió libre, sin botones ni modificadores pulsados. Mueve el puntero durante una repetición y comprueba que la app no lo reposiciona. Repite con pulsación corta y otra barra, por ejemplo una ventana estándar de AppKit. Registra por separado teclado físico y eventos Quartz. Cierra solo las ventanas de prueba y retira el perfil temporal una vez que su proceso termine.

Para comprobar la vía directa, deja una única ventana en el perfil desechable con vuelta al origen activada y sin asignación del Dock. Confirma la pertenencia nativa al destino, que el escritorio visible no haya cambiado durante el envío y que una ventana nueva aparezca en el origen. Repite con otra ventana minimizada y otra en un escritorio oculto. En ambos casos debe usarse el Dock y respetarse cada ID ajeno. Con `AMSPACE_TRACE_TRANSFERS=1`, las líneas `single` y `dock` identifican la petición. Solo la comprobación nativa acredita la llegada.

### Comprobar la transición opcional

En macOS 27.3 o posterior, contrasta el estado de Grabación de pantalla al pie de Ajustes con los campos independientes `requested` y `capture` de Copiar diagnóstico. El permiso se consulta sin solicitarlo al abrir Ajustes y se actualiza con el temporizador de la ventana visible. Comprueba los textos con el efecto desactivado y activado. No restablezcas permisos para probar una combinación ausente.

Con la instancia habitual cerrada, el ratón y el teclado libres, dos escritorios normales en la principal y permisos de Accesibilidad y Grabación de pantalla para el proceso de prueba, ejecuta desde la raíz del proyecto en macOS 27.3 o posterior.

```sh
bin=dist/AMSpace.app/Contents/MacOS/amspace
"$bin" --check-manual-transfer --dock-fixture --smooth-fixture --custom-title-fixture
# Comparación histórica que sí usa el puntero
"$bin" --check-manual-transfer --smooth-fixture --custom-title-fixture
"$bin" --check-manual-transfer --smooth-fixture --cancel-fixture
"$bin" --check-manual-transfer --smooth-fixture --stationary-fixture
"$bin" --check-manual-transfer --smooth-fixture --stationary-fixture --cancel-fixture
"$bin" --check-manual-transfer --smooth-fixture --follow-fixture
```

El diagnóstico usa un dominio aislado y los mismos gestos interactivos que `--check-manual-transfer`. Exige una captura válida y que el panel propio quede en su capa independiente. La opción de seguimiento regresa al terminar la prueba. Comprueba también el atajo con la aplicación instalada y las dos ventanas desechables. En **Copiar diagnóstico**, revisa el permiso de esa instancia y `transición=true` junto a la confirmación. Si deniegas el permiso, el diagnóstico estricto debe fallar y el atajo normal debe seguir funcionando con el recorrido visible. No restablezcas permisos para probarlo.

## Diagnóstico por síntoma

| Síntoma | Comprobar primero |
|---|---|
| La app nueva no aparece | Instancia anterior y bloqueo; ruta del ejecutable/bundle |
| Cambia el número pero no el escritorio | Confirmación nativa de `space_switch`; no usar un setter de metadatos como sustituto del gesto real |
| No se mueve entre escritorios en otro equipo | Confirmar versión/arquitectura de macOS, versión de AMSpace, AX y estado de Atajos. `--diagnose` distingue `Accessibility` de `Native Space transfer`; macOS 13 como mínimo del bundle no garantiza que el puente privado esté disponible en todas las versiones |
| Capturas de pantalla al enviar | ⌘⇧1–9 incluye los atajos de captura ⌘⇧3/4/5. Probar «Enviar ventana a escritorio» con ⌃⌘ y verificar físicamente. No prometer que el tap venza a atajos del sistema ni concluir que esto explica por sí solo un fallo de ⌘⇧1/2 |
| Solo falla un destino | Footer de ajustes, pertenencia nativa, caché y clasificación de entradas auxiliares; no asumir conflicto del atajo |
| La ventana se ajusta al entrar | Probar `cargo test return_to_space_` y, con el Mac libre, `--check-window-motion --reentry-fixture`. Revisar las reservas de huecos, discrepancias entre AX y WindowServer y colocación oculta. |
| Foco cambia al abrir preview | Panel activable, captura del ratón o foco/raise incidental |
| Ventana vuelve al monitor anterior | Cancelación de animaciones/verificaciones, pertenencia nativa y retención breve del monitor |
| AX no disponible tras compilar | Firma/ruta/TCC antes de cambiar el algoritmo; contrastar con el estado de la instancia abierta desde Aplicaciones, pues `--diagnose` ejecuta otro proceso; no resetear permisos globales |
| Error de descarga de Releases | Verificar también la URL pública del ZIP que usa el catálogo y sus bytes; un 504 del host alternativo no prueba un fallo de firma |

## Publicar trabajo

Para documentación: comprobar enlaces/rutas, revisar el diff, hacer commit y push a la rama acordada. No modificar binarios, versión ni catálogo para publicar solo estas guías.

Para una app nueva: [UPDATES.md](UPDATES.md) es el procedimiento de referencia. El artefacto de CI no sustituye al ZIP firmado con la clave del Llavero. Mantén alineados código, plist, notas y paquete; publica el ZIP inmutable y verifica su descarga antes de anunciar el feed. Registra el commit de código, CI, checksum, instalación comprobada y límites de validación. No conviertas datos locales ignorados en requisitos de publicación.

`AXIsProcessTrusted` consulta el proceso actual, según la [documentación de Apple](https://developer.apple.com/documentation/applicationservices/1460720-axisprocesstrusted). Los atajos de captura del sistema se describen en la [guía de Apple](https://support.apple.com/en-euro/guide/mac-help/mh26782/mac); un resultado diferente entre el diagnóstico y la app gráfica requiere contrastar sus estados, no asumir una causa de TCC sin comprobarla.

## Cambios de estabilidad en la candidata 0.8

La pausa por Space cancela baselines de gesto para que un mouse-up retrasado no confirme geometría anterior. La reentrada conserva las verificaciones de los contextos que realmente mantuvieron Space y área: su retry no debe empezar de nuevo tras cada cambio de otro monitor. `MembershipGrace` distingue una lectura incierta de una ventana positivamente confirmada en la instantánea nativa; esta última conserva su hueco aunque AX tarde más de 650 ms, sin recibir escrituras mientras sea incierta.

Las plantillas con nombre reutilizan la serialización ordinal de `Desktop`, validan el mismo número de huecos y se aplican mediante una propuesta antes de confirmar. No cambiar las preferencias globales de rejilla al aplicar un diseño en una sola pantalla. El guardado rápido histórico conserva su contrato anterior.

Para soporte de la instancia que está fallando, **General → Copiar diagnóstico** evita confundir su permiso con el de un proceso lanzado desde Terminal. Incluye un historial acotado de acciones resueltas, sin registrar teclas arbitrarias. El aviso genérico de tamaño no constituye un resultado de traslado.
