//! Authored settings, sidebar, menu, tooltip, accessibility and feedback strings.
pub(super) fn english(text: &str) -> Option<&'static str> {
    Some(match text {
        "Organización inteligente" => "Smart organization",
        "Desactivada" => "Off",
        "Solo geometría" => "Geometry only",
        "Aprendizaje local" => "Local learning",
        "★ indica una sugerencia en Plantillas o Apilar con… Tú decides si aplicarla. Solo geometría compara tamaños sin guardar hábitos." => {
            "★ marks a suggestion in Templates or Stack with… You decide whether to apply it. Geometry only compares sizes without saving habits."
        }
        "Aprendizaje local guarda hasta 64 patrones de apps (ID), orientación y recuentos de plantillas y apilados. Sin títulos, capturas ni envíos. Preferencias sin cifrado propio, sujetas a copias de seguridad. Desactivar conserva los datos." => {
            "Local learning stores up to 64 patterns of app IDs, orientation and counts of layout and stacking choices. No titles, screenshots or uploads. Preferences have no additional encryption and may be backed up. Turning this off keeps the data."
        }
        "Consultar patrones…" => "Review patterns…",
        "Borrar patrones" => "Clear patterns",
        "Excluir app y borrar sus patrones…" => "Exclude app and clear its patterns…",
        "Horizontal" => "Landscape",
        "Vertical" => "Portrait",
        "Apilar" => "Stack",
        "No hay patrones guardados." => "No saved patterns.",
        "Patrones de este Mac" => "Patterns on this Mac",
        "Del más reciente al más antiguo. Borrar patrones conserva las exclusiones y el modo elegido. No elimina copias de seguridad." => {
            "Most recent first. Clearing patterns keeps your exclusions and mode. It does not erase backups."
        }
        "Patrones borrados. Se conservan el modo y las exclusiones." => {
            "Patterns cleared. Mode and exclusions kept."
        }
        "Apilar con…" => "Stack with…",
        "Mover ventanas ya visibles" => "Move windows already on screen",
        "Si el agente necesita el foco, elige «Nunca mover» para esa app." => {
            "If the agent needs focus, choose “Never move” for that app."
        }
        "Actividad en segundo plano" => "Background activity",
        "Avisa de ventanas nuevas en otros escritorios. macOS puede mostrarlas o darles el foco. Sin un origen claro, pueden quedarse aquí." => {
            "Get alerts for new windows on other desktops. macOS may show or focus them. If their origin is unclear, they may stay here."
        }
        "Aviso en la barra" => "Menu bar alert",
        "Sin aviso" => "No alert",
        "Punto" => "Dot",
        "Pulso y punto" => "Pulse and dot",
        "Destacar en la vista previa" => "Highlight in preview",
        "Reglas por aplicación" => "App rules",
        "Solo se mueve entre escritorios de la misma pantalla. Un destino fijo también afecta a las ventanas que abras tú." => {
            "Windows move only between desktops on the same display. A fixed destination also applies to windows you open yourself."
        }
        "Elegir aplicación…" => "Choose app…",
        "Aplicación de destino" => "Destination app",
        "Escritorio de destino" => "Destination desktop",
        "Automático" => "Automatic",
        "Nunca mover" => "Never move",
        ", actividad pendiente" => ", pending activity",

        "Idioma, inicio, actualizaciones y ayuda" => "Language, startup, updates and help",
        "Apariencia del indicador y de los escritorios" => "Indicator and desktop appearance",
        "Borde, foco y actividad en otros escritorios" => {
            "Border, focus and activity on other desktops"
        }
        "Escenas, distribuciones, gestos y pestañas" => "Scenes, layouts, gestures and tabs",
        "Navegación, traslado y combinaciones de teclas" => {
            "Navigation, window moves and key combinations"
        }
        "Ir a…" => "Go to…",
        "Ir a un ajuste" => "Go to a setting",
        "Combinaciones de teclas" => "Key combinations",
        "Atajos de pestañas" => "Tab shortcuts",
        "Datos técnicos" => "Technical details",
        "Ideas y errores" => "Ideas and issues",
        "Preferencias" => "Preferences",
        "Escritorio activo" => "Active desktop",
        "Iconos del escritorio" => "Desktop icons",
        "Mostrar u ocultar" => "Show or hide",
        "Mostrar u ocultar iconos del escritorio" => "Show or hide desktop icons",
        "⌥ + clic en AMSpace en la barra de menús" => "Option-click AMSpace in the menu bar",
        "Visibilidad habitual del escritorio" => "Regular desktop visibility",
        "«Mostrar escritorio» revela los elementos" => "Show Desktop reveals hidden items",
        "Escritorio privado para grabar" => "Private desktop for recording",
        "Fondo privado activado. Comprueba la vista previa de tu grabador antes de compartir." => {
            "Private backdrop enabled. Check your recorder's preview before sharing."
        }
        "Ocultar iconos de Finder" => "Hide Finder icons",
        "Iconos de Finder (ajuste gestionado)" => "Finder icons (managed setting)",
        "Iconos de Finder (no disponible)" => "Finder icons (unavailable)",
        "Ocultar widgets del escritorio" => "Hide desktop widgets",
        "Widgets del escritorio (ajuste gestionado)" => "Desktop widgets (managed setting)",
        "Widgets del escritorio (no disponible)" => "Desktop widgets (unavailable)",
        "Preferencia guardada. «Mostrar escritorio» revela los elementos temporalmente." => {
            "Setting saved. Show Desktop temporarily reveals hidden items."
        }
        "Ajuste guardado: ocultar iconos de Finder. Los widgets tienen su propio control." => {
            "Setting saved: hide Finder icons. Desktop widgets have their own control."
        }
        "Ajuste guardado: mostrar iconos de Finder." => "Setting saved: show Finder icons.",
        "Ajuste guardado: ocultar widgets del escritorio." => {
            "Setting saved: hide desktop widgets."
        }
        "Ajuste guardado: mostrar widgets del escritorio." => {
            "Setting saved: show desktop widgets."
        }
        "La organización gestiona este ajuste del escritorio." => {
            "Your organization manages this desktop setting."
        }
        "No se pudo cambiar este ajuste del escritorio." => "Couldn't change this desktop setting.",
        "Atajo para deshacer" => "Undo shortcut",
        "Deshacer organización" => "Undo layout change",
        "Portátil" => "Laptop",
        "Estación" => "Desk setup",
        "Colocación y gestos" => "Placement and gestures",
        "Pestañas del mosaico" => "Tiling tabs",
        "Gestionar escenas…" => "Manage scenes…",
        "Excepciones" => "Exceptions",
        "Soporte" => "Support",
        "Activa Mosaico en Ajustes para usar escenas de trabajo." => {
            "Enable tiling in Settings to use work scenes."
        }
        "Concede Accesibilidad para usar escenas de trabajo." => {
            "Grant Accessibility access to use work scenes."
        }
        "Termina el gesto de mosaico antes de continuar." => {
            "Finish the tiling gesture before continuing."
        }
        "Escena guardada. Está disponible en el selector de plantillas." => {
            "Scene saved. It is available in the layout picker."
        }
        "La pantalla o sus ventanas han cambiado. Pulsa Revisar." => {
            "The display or its windows changed. Click Review."
        }
        "No hay ventanas en mosaico para guardar." => "There are no tiled windows to save.",
        "Plantilla guardada. Aún no hay ventanas en mosaico en esta pantalla." => {
            "Layout saved. There are no tiled windows on this display yet."
        }
        "Hay un grupo de pestañas que no pertenece a la escena. Sepáralo antes de cargar." => {
            "A tab group is not part of the scene. Separate it before loading."
        }
        "macOS no confirmó la colocación. Se intentó recuperar la posición anterior; revisa las ventanas." => {
            "macOS did not confirm placement. Previous positions were requested; review the windows."
        }
        "Arrastra al recuadro" => "Drag into the card",
        "TERCIO SUPERIOR" => "UPPER THIRD",
        "ZONA INFERIOR" => "LOWER ZONE",
        " · no cabe" => " · does not fit",
        " · seleccionada" => " · selected",
        "Escenas de trabajo…" => "Work scenes…",
        "Escenas de trabajo" => "Work scenes",
        "Plantillas" => "Layouts",
        "Ver todas…" => "View all…",
        "Intro: cargar escena · Esc: cancelar" => "Return: load scene · Esc: cancel",
        "Esta escena ya no está guardada. Elige otra." => {
            "This scene is no longer saved. Choose another."
        }
        "Guarda el mosaico visible de cada pantalla y recupéralo desde el selector de plantillas." => {
            "Save each display’s visible layout and restore it from the layout picker."
        }
        "Selecciona una escena para cargarla o pulsa Revisar para elegir ventanas." => {
            "Select a scene to load it, or click Review to choose windows."
        }
        "Nombre de la nueva escena" => "New scene name",
        "Guardar escena actual" => "Save current scene",
        "Escenas guardadas" => "Saved scenes",
        "Revisar" => "Review",
        "Aplicar escena" => "Apply scene",
        "Cargar" => "Load",
        "Hay pantallas de la escena que no están disponibles." => {
            "Some of the scene’s displays are unavailable."
        }
        "La pantalla o el escritorio han cambiado. Vuelve a cargar la escena." => {
            "The display or desktop changed. Load the scene again."
        }
        "Hay varios escritorios posibles. Abre el correcto y vuelve a cargar la escena." => {
            "Several desktops match. Open the correct one and load the scene again."
        }
        "Abriendo aplicaciones y esperando sus ventanas…" => {
            "Opening apps and waiting for their windows…"
        }
        "Pantalla sin mosaico disponible" => "No available layout on this display",
        "Sin ventana compatible" => "No matching window",
        "Elige una ventana…" => "Choose a window…",
        "Omitir puesto" => "Skip slot",
        "La revisión de ventanas aparecerá aquí." => "The window review will appear here.",
        "Guarda una escena para empezar." => "Save a scene to get started.",
        "Revisa los destinos antes de aplicar la escena." => {
            "Review the destinations before applying the scene."
        }
        "Asigna ventanas distintas u omite los puestos que no puedas completar." => {
            "Assign different windows or skip the slots you cannot fill."
        }
        "No hay ventanas compatibles en los mosaicos visibles." => {
            "There are no matching windows in the visible tiled desktops."
        }
        "Se aplicarán solo los puestos con ventana asignada." => {
            "Only slots with an assigned window will be applied."
        }
        "No uses la misma ventana en dos puestos." => "Do not use the same window in two slots.",
        "Asigna al menos una ventana para aplicar la escena." => {
            "Assign at least one window to apply the scene."
        }
        "Confirmar" => "Confirm",
        "Pulsa Confirmar para eliminar esta escena." => "Click Confirm to delete this scene.",
        "Activa el mosaico y espera a que termine la transición." => {
            "Enable tiling and wait for the transition to finish."
        }
        "Escena aplicada." => "Scene applied.",
        "Escena aplicada con puestos omitidos." => "Scene applied with some slots skipped.",
        "No se puede guardar esta escena." => "This scene cannot be saved.",
        "Ya existe una escena con ese nombre." => "A scene with that name already exists.",
        "La biblioteca admite hasta 64 escenas." => "The library holds up to 64 scenes.",
        // Sidebar and page titles.
        "Accesibilidad…" => "Accessibility…",
        "Navegación y traslado de ventanas" => "Navigation and window transfer",
        "Activar atajos de navegación y traslado" => "Enable navigation and transfer shortcuts",
        "Dar prioridad a los atajos de AMSpace" => "Prioritize AMSpace shortcuts",
        "Enviar a pantalla derecha" => "Send to right display",
        "Ventanas" => "Windows",
        "Barra de menús" => "Menu bar",
        "Mosaico" => "Tiling",
        "Atajos" => "Shortcuts",
        "General" => "General",
        "Acerca de" => "About",
        "Salir" => "Quit",
        "Secciones de ajustes" => "Settings sections",
        "Aplicación" => "Application",
        "AMSpace · menú de acciones" => "AMSpace · actions menu",
        "Ajustes de AMSpace" => "AMSpace Settings",
        "Ajustes…" => "Settings…",
        // Status item and desktop menu.
        "Elegir escritorio" => "Choose a desktop",
        ", activo" => ", active",
        // Window page.
        "Borde de la ventana activa" => "Active window border",
        "Color" => "Color",
        "Color del borde" => "Border color",
        "Índigo" => "Indigo",
        "Menta" => "Mint",
        "Ámbar" => "Amber",
        "Rosa" => "Rose",
        "Grosor" => "Thickness",
        "Grosor del borde en puntos" => "Border thickness in points",
        "Enfocar al pasar el cursor" => "Focus on hover",
        "Traer al primer plano" => "Bring to front",
        "Mantén ⌥ para pausar el foco automático." => "Hold ⌥ to pause automatic focus.",
        // Shortcuts page.
        "Los atajos cambian los escritorios de la pantalla principal." => {
            "Shortcuts switch the desktops of the main display."
        }
        "macOS, otras herramientas de teclado y la entrada segura pueden limitarla." => {
            "macOS, other keyboard tools and secure input may limit it."
        }
        "Sugerencias…" => "Suggestions…",
        "Cambiar a escritorio" => "Switch to desktop",
        "Enviar ventana a escritorio" => "Send window to desktop",
        "Enviar a pantalla izquierda" => "Send to left display",
        "Ventana flotante / mosaico" => "Floating window / tiling",
        "Selector de plantillas" => "Layout picker",
        "Pestaña anterior" => "Previous tab",
        "Pestaña siguiente" => "Next tab",
        "Separar pestaña activa" => "Detach active tab",
        "Activar atajos de pestañas (requiere Mosaico)" => {
            "Enable tab shortcuts (requires tiling)"
        }
        "Al enviar a otro escritorio, permanecer en el origen" => {
            "Stay on the source when sending to another desktop"
        }
        "Los escritorios se numeran por pantalla. Flotante y selector requieren Mosaico activo." => {
            "Desktops are numbered per display. Floating and the picker require active tiling."
        }
        "Prioridad activa" => "Priority active",
        "Prioridad suspendida; vuelve a activar el check para reintentar" => {
            "Priority suspended; re-enable the check to retry"
        }
        "Prioridad no disponible; se usan reservas normales" => {
            "Priority unavailable; normal reservations are used"
        }
        "Prioridad desactivada" => "Priority disabled",
        " · navegación desactivada" => " · navigation disabled",
        "\nEl envío entre escritorios no está disponible en este macOS." => {
            "\nDesktop sending is unavailable on this macOS."
        }
        "Ese escritorio no existe en la pantalla principal." => {
            "That desktop does not exist on the main display."
        }
        "Esa combinación coincide con otro atajo de AMSpace. Se conservan los ajustes anteriores." => {
            "That combination matches another AMSpace shortcut. The previous settings are kept."
        }
        // Tiling page.
        "Activar mosaico" => "Enable tiling",
        "Mosaico en este escritorio" => "Tiling on this desktop",
        "Distribuciones predeterminadas" => "Default layouts",
        "Pantalla apaisada" => "Landscape display",
        "Pantalla vertical" => "Portrait display",
        "Se usan si el escritorio no tiene una plantilla propia." => {
            "Used when the desktop has no layout of its own."
        }
        "Selecciona un escritorio" => "Select a desktop",
        "Configura los atajos en la sección Atajos." => {
            "Configure shortcuts in the Shortcuts section."
        }
        "Rebote suave al redimensionar" => "Gentle bounce when resizing",
        "Animar colocaciones" => "Animate placements",
        "Diagnosticar ventana…" => "Inspect window…",
        "Abrir Accesibilidad" => "Open Accessibility settings",
        "Ver plantillas" => "View templates",
        "Incluir en el mosaico" => "Include in layout",
        "Volver a detectar" => "Detect again",
        "Zona superior: flotante / mosaico" => "Top zone: floating / tiling",
        "Al mover una ventana aparece un recuadro arriba, en el centro de la pantalla. Suelta dentro para hacerla flotante o devolverla al mosaico; salir cancela." => {
            "Moving a window shows a box at the top center of the display. Drop inside to make it floating or return it to tiling; leaving cancels."
        }
        "Colocación inteligente" => "Smart placement",
        "Previsualizar al redimensionar" => "Preview while resizing",
        "Ajustar vecinas durante el arrastre" => "Adjust neighboring windows while dragging",
        "Mueve las ventanas vecinas al redimensionar. Si se desactiva, se ajustan al soltar; la guía es independiente." => {
            "Move neighboring windows as you resize. When off, they adjust on release; the guide is independent."
        }
        "Bordes magnéticos" => "Magnetic edges",
        "Encaja las divisiones del mosaico en los tercios y la mitad. Desactívalo para redimensionar sin atracción, brillo ni respuesta háptica." => {
            "Snap tile dividers to thirds and halfway. Turn off to resize without snapping, the highlight, or haptic feedback."
        }
        "Agrupar como pestañas" => "Group as tabs",
        "Máximo de pestañas (2–20)" => "Maximum tabs (2–20)",
        "Máximo de pestañas" => "Maximum tabs",
        "Alineación de pestañas" => "Tab alignment",
        "Izquierda" => "Left",
        "Centro" => "Center",
        "Rejilla y plantillas…" => "Grid and layouts…",
        "Apps flotantes…" => "Floating apps…",
        "El máximo de pestañas admite valores enteros entre 2 y 20." => {
            "The maximum tabs accepts whole numbers between 2 and 20."
        }
        "Espiral" => "Spiral",
        "Cuadrícula" => "Grid",
        "Principal" => "Main",
        "Principal centrada" => "Centered main",
        "Principal vertical" => "Vertical main",
        "3 columnas" => "3 columns",
        "3 filas" => "3 rows",
        "4 columnas" => "4 columns",
        "4 filas" => "4 rows",
        "Centrada" => "Centered",
        // Layout picker settings panel.
        "Selector de distribuciones" => "Layout picker",
        "Plantillas en la pantalla del cursor" => "Layouts on the cursor display",
        "Previsualiza con el ratón o las flechas. Intro aplica; Esc cancela." => {
            "Preview with the mouse or arrow keys. Return applies; Escape cancels."
        }
        "Abrir selector" => "Open picker",
        "Buscar atajos libres" => "Find free shortcuts",
        "Busca sugerencias en este Mac" => "Search suggestions on this Mac",
        "Usar sugerido" => "Use suggested",
        "Se comprueban reservas globales y atajos del sistema.\nOtras apps pueden tener atajos propios no detectables." => {
            "Global reservations and system shortcuts are checked.\nOther apps may have their own undetectable shortcuts."
        }
        "Mostrar plantillas" => "Show layouts",
        "Atajo listo · abre el selector en la pantalla del cursor." => {
            "Shortcut ready · opens the picker on the cursor display."
        }
        "Atajo no disponible: revisa tiling, Accesibilidad o la combinación." => {
            "Shortcut unavailable: check tiling, Accessibility or the combination."
        }
        "No se pudieron consultar los atajos del sistema." => {
            "System shortcuts could not be queried."
        }
        "No se encontraron combinaciones libres. Prueba otra tecla." => {
            "No free combinations found. Try another key."
        }
        "Sugerencias comprobadas en este Mac. Elige una y pulsa Usar sugerido." => {
            "Suggestions verified on this Mac. Pick one and press Use suggested."
        }
        "Reanuda Mosaico antes de cambiar la plantilla." => {
            "Resume tiling before changing the layout."
        }
        "Activa tiling y Accesibilidad para usar las plantillas." => {
            "Enable tiling and Accessibility to use layouts."
        }
        "Activa el mosaico en el escritorio de esta pantalla." => {
            "Enable tiling on this display's desktop."
        }
        "La pantalla o sus ventanas han cambiado. Abre de nuevo el selector." => {
            "The display or its windows changed. Open the picker again."
        }
        // Grid and custom layouts panel.
        "Rejilla y plantillas" => "Grid and layouts",
        "Ajustar tamaños a una rejilla virtual" => "Fit sizes to a virtual grid",
        "Activar rejilla virtual" => "Enable virtual grid",
        "Las divisiones se alinean sin dejar huecos entre ventanas." => {
            "Divisions align without gaps between windows."
        }
        "Columnas (2–240)" => "Columns (2–240)",
        "Filas (2–60)" => "Rows (2–60)",
        "Aplicar rejilla" => "Apply grid",
        "Plantillas personalizadas" => "Custom layouts",
        "Nombre de la plantilla" => "Layout name",
        "Guardar actual" => "Save current",
        "Plantillas guardadas" => "Saved layouts",
        "Eliminar" => "Delete",
        "Aplicar plantilla" => "Apply layout",
        "Copia rápida del escritorio actual" => "Quick copy of the current desktop",
        "Guardar copia rápida" => "Save quick copy",
        "Restaurar copia rápida" => "Restore quick copy",
        "Se guardan divisiones y proporciones; no se abren aplicaciones." => {
            "Divisions and proportions are saved; no apps are opened."
        }
        "Ninguna plantilla guardada" => "No saved layout",
        "ventana" => "window",
        "ventanas" => "windows",
        "Guarda el mosaico actual.\nReutilízalo con otras ventanas." => {
            "Save the current tiling.\nReuse it with other windows."
        }
        "Espera a que termine la operación actual antes de cambiar una plantilla." => {
            "Wait for the current operation to finish before changing a layout."
        }
        "Espera a que termine el traslado antes de cambiar Mosaico." => {
            "Wait for the transfer to finish before changing tiling."
        }
        "Espera a que termine el traslado o cambio de escritorio antes de pausar." => {
            "Wait for the transfer or desktop switch to finish before pausing."
        }
        "Espera a que termine el cambio de escritorio o el traslado anterior." => {
            "Wait for the desktop change or previous transfer to finish."
        }
        "Plantilla eliminada. El mosaico actual se conserva." => {
            "Layout deleted. The current tiling is kept."
        }
        "Plantilla guardada. Puedes aplicarla en otros escritorios con el mismo número de ventanas." => {
            "Layout saved. You can apply it on other desktops with the same number of windows."
        }
        "Plantilla aplicada conservando sus divisiones y proporciones." => {
            "Layout applied keeping its divisions and proportions."
        }
        "Las ventanas o la pantalla han cambiado, o sus tamaños mínimos no caben en esta distribución." => {
            "The windows or the display changed, or their minimum sizes do not fit this distribution."
        }
        "Introduce columnas entre 2 y 240 y filas entre 2 y 60." => {
            "Enter columns between 2 and 240 and rows between 2 and 60."
        }
        "Rejilla actualizada. Activa la casilla para aplicarla." => {
            "Grid updated. Enable the checkbox to apply it."
        }
        "Distribución guardada para este escritorio." => "Distribution saved for this desktop.",
        "Activa tiling y abre ventanas en este escritorio primero." => {
            "Enable tiling and open windows on this desktop first."
        }
        "Distribución restaurada." => "Distribution restored.",
        "No hay una distribución compatible con estas ventanas y pantalla." => {
            "No distribution matches these windows and display."
        }
        "Reanuda Mosaico antes de trasladar una ventana." => {
            "Resume tiling before moving a window."
        }
        "Preparando traslado de ventana…" => "Preparing window transfer…",
        "Ventana enviada al destino." => "Window sent to the destination.",
        "La ventana cambió de ubicación antes de confirmar el traslado." => {
            "The window moved before the transfer was confirmed."
        }
        // Floating apps panel.
        "Aplicaciones flotantes" => "Floating apps",
        "Abrir como flotantes" => "Open as floating",
        "Se aplica a las nuevas ventanas de estas aplicaciones." => {
            "It applies to new windows of these apps."
        }
        "Puedes devolver cada ventana al tile con tu atajo." => {
            "You can return each window to the tile with your shortcut."
        }
        "Añadir aplicación…" => "Add app…",
        "Cerrar" => "Close",
        "Ninguna aplicación: las ventanas usarán mosaico." => "No apps: windows will use tiling.",
        "Quitar" => "Remove",
        "Selecciona una aplicación" => "Select an app",
        "La aplicación seleccionada no tiene identificador de bundle." => {
            "The selected app has no bundle identifier."
        }
        // General page.
        "Abrir al iniciar sesión" => "Open at login",
        "Actualizaciones" => "Updates",
        "Buscar ahora" => "Check now",
        "Buscar automáticamente" => "Check automatically",
        "Buscar actualizaciones automáticamente" => "Check for updates automatically",
        "Historial de versiones" => "Version history",
        "Copiar diagnóstico" => "Copy diagnostics",
        "Instalación y ayuda…" => "Installation and help…",
        "Enviar feedback…" => "Send feedback…",
        "Idioma" => "Language",
        "Sistema" => "System",
        "Vuelve a abrir AMSpace para aplicar el idioma." => "Reopen AMSpace to apply the language.",
        "El idioma del sistema elige español o inglés. El cambio se aplica al volver a abrir AMSpace." => {
            "System language chooses Spanish or English. Changes apply when you reopen AMSpace."
        }
        "Creado por Alberto Martín" => "Created by Alberto Martín",
        "Tu espacio. Tu foco." => "Your space. Your focus.",
        "© 2026 Alberto Martín · Licencia MIT" => "© 2026 Alberto Martín · MIT License",
        // Menu bar widget page.
        "Fondo del widget" => "Widget background",
        "Seleccionado" => "Selected",
        "Escritorios" => "Desktops",
        "Puntos" => "Dots",
        "Números" => "Numbers",
        "Iconos" => "Icons",
        "Preview al pasar por un escritorio" => "Preview on desktop hover",
        "Borde al reelegir el escritorio" => "Border when reselecting the desktop",
        "No hay escritorios disponibles en esta pantalla." => {
            "No desktops are available on this display."
        }
        "Actualizaciones disponibles en el paquete instalado." => {
            "Updates are available in the installed package."
        }
        // Permission, pause, tips and status feedback.
        "● Accesibilidad concedida" => "● Accessibility granted",
        "○ Borde, foco y tiling requieren Accesibilidad" => {
            "○ Border, focus and tiling require Accessibility"
        }
        "Concede el permiso y vuelve a esta ventana para activarlo." => {
            "Grant the permission and return to this window to enable it."
        }
        "Concede Accesibilidad a AMSpace para gestionar las ventanas." => {
            "Grant Accessibility to AMSpace to manage windows."
        }
        "Autoriza AMSpace en Ajustes del Sistema → Ítems de inicio." => {
            "Allow AMSpace in System Settings → Login Items."
        }
        "No se pudo cambiar. Instala AMSpace.app en Aplicaciones." => {
            "Could not change it. Install AMSpace.app in Applications."
        }
        "Diagnóstico copiado. Incluye estado y geometría, sin títulos ni contenido de ventanas." => {
            "Diagnostics copied. Includes state and geometry, without window titles or content."
        }
        "No se pudo copiar el diagnóstico." => "The diagnostics could not be copied.",
        "Pausar Mosaico" => "Pause tiling",
        "Reanudar Mosaico" => "Resume tiling",
        "Mosaico está en pausa. Reanúdalo en Ajustes." => {
            "Tiling is paused. Resume it in Settings."
        }
        "Mosaico está en pausa. Pulsa Reanudar Mosaico antes de cambiar la distribución." => {
            "Tiling is paused. Press Resume tiling before changing the layout."
        }
        "Mosaico está desactivado. Puedes activarlo en Ajustes → Mosaico." => {
            "Tiling is disabled. You can enable it in Settings → Tiling."
        }
        "Mosaico en pausa. Conserva la distribución y deja de colocar ventanas. Reanúdalo en la barra lateral de Ajustes." => {
            "Tiling paused. The layout is kept and windows stop being placed. Resume it in the Settings sidebar."
        }
        "Mosaico reanudado." => "Tiling resumed.",
        "Activa Mosaico en Ajustes para gestionar las pestañas." => {
            "Enable tiling in Settings to manage tabs."
        }
        "Espera a que termine la transición o cierra el selector de plantillas." => {
            "Wait for the transition to finish or close the layout picker."
        }
        "Mostrar escritorio: el mosaico está en pausa." => "Show desktop: tiling is paused.",
        "La plantilla no admite estas ventanas o el escritorio ha cambiado." => {
            "The layout does not fit these windows or the desktop changed."
        }
        "Agrupa soltando una ventana en la parte superior de otra. Arrastra una pestaña para separarla; clic derecho para ver sus acciones." => {
            "Group by dropping a window on top of another. Drag a tab to detach it; right-click to see its actions."
        }
        "En la barra reordenas; fuera eliges destino. ⌥: colocar sin apilar. Clic derecho: Colocar en… y otras acciones; ×: cierre normal." => {
            "Reorder within the bar; choose a destination outside. ⌥: place without grouping. Right-click: Place in… and more actions; ×: normal close."
        }
        "Arrastra para reordenar o colocar; mantén ⌥ para no apilar." => {
            "Drag to reorder or place; hold ⌥ to avoid grouping."
        }
        // Tab context menu and main menu.
        "Separar del grupo" => "Detach from group",
        "Hacer flotante" => "Make floating",
        "Colocar en…" => "Place in…",
        "No hay posiciones disponibles" => "There are no available positions",
        "Mover a otro grupo" => "Move to another group",
        "No hay otros grupos en este escritorio y pantalla" => {
            "There are no other groups on this desktop and display"
        }
        "Cerrar ventana" => "Close window",
        "Ayuda de pestañas…" => "Tabs help…",
        "Ir al escritorio…" => "Go to desktop…",
        "Acerca de AMSpace" => "About AMSpace",
        "Buscar actualizaciones…" => "Check for updates…",
        "Pausar / reanudar Mosaico" => "Pause / resume tiling",
        "Salir de AMSpace" => "Quit AMSpace",
        _ => return None,
    })
}
