AMSpace 0.10.8 — Restauración de escenas aunque cambie el contenido de las ventanas.

- Cada puesto se recupera con una ventana de la misma app aunque cambie el título. Se conservan tamaños, posiciones, ventanas flotantes y grupos de pestañas de AMSpace con su orden y selección activa.
- Si faltan varias ventanas de una app abierta, AMSpace recupera las minimizadas y solicita nuevas en la misma instancia cuando la aplicación lo permite.
- No modifica los documentos ni las pestañas internas de cada app. Si no puede completar la escena, no sustituye la distribución actual por un reparto parcial.

English

- Each slot is restored using a window from the same app, even if its title has changed. Sizes, positions, floating windows, AMSpace tab order and active tabs are preserved.
- If a running app is missing several windows, AMSpace recovers minimized windows and requests new ones in the same instance where supported.
- Documents and apps’ own tabs are not changed. An incomplete restore does not replace the current layout.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
