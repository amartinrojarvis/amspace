AMSpace 0.10.21 — Entrada al mosaico y primer arrastre

Las ventanas que macOS muestra antes de que su aplicación permita colocarlas vuelven a comprobarse durante el arranque. La comprobación termina cuando la ventana entra en el mosaico o desaparece; no añade sondeo permanente.

El primer arrastre conserva su ventana de origen aunque el inventario aún esté arrancando. La selección de pestañas consulta la ventana elegida; las escenas verifican la distribución antes de minimizar sobrantes.

English

AMSpace retries windows that appear before their app exposes them to Accessibility. Discovery is bounded and stops when the window is admitted or disappears; there is no new idle polling.

The first drag retains its source while discovery is starting. Tab selection looks up the chosen window directly, and scenes verify placement before minimizing extra windows.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
