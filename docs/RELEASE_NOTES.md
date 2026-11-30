AMSpace 0.10.11 — Restauración verificable de escenas.

- AMSpace coordina el cambio de escritorio, la recuperación de ventanas y el mosaico como una sola operación. Reutiliza ventanas abiertas, incluidas las de otra pantalla, antes de abrir otras.
- La carga comprueba los marcos, los escritorios, las ventanas minimizadas y la pestaña al frente de cada grupo antes de anunciar éxito. Si macOS no completa un paso, indica el motivo y distingue si se pudo verificar la recuperación.
- Usa eventos de macOS y comprobaciones acotadas solo mientras hay una carga en curso; no añade un reloj en reposo.

English

- AMSpace coordinates Space navigation, window recovery and tiling as one operation. It reuses open windows, including those on other displays, before opening new ones.
- Scene loading checks frames, desktops, minimized windows and the front tab of each stack before announcing success. If macOS cannot complete a step, AMSpace reports the reason and whether recovery was verified.
- Uses macOS events and bounded checks only during an active restore; no idle timer is added.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
