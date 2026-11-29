AMSpace 0.10.1 — Corrección del mosaico y Finder.

- Las carpetas normales de Finder vuelven a entrar en el mosaico. El escritorio y los paneles auxiliares de Finder no ocupan huecos.
- Si una app abre varias ventanas a la vez, admitir una no cancela la comprobación pendiente de sus hermanas.
- El atajo flotante/mosaico indica si la ventana activa no está gestionada o no cabe, en vez de esperar otro evento para mostrar el aviso.

English

- Finder folder windows tile again without treating the desktop or utility panels as tiles.
- When an app opens several windows at once, admitting one no longer cancels a pending check for another.
- The floating/tiling shortcut now reports an unmanaged active window or a layout that cannot fit it, without waiting for another event.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
La validación física de latencia y consumo sigue pendiente / Physical latency and energy validation is still pending.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
