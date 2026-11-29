AMSpace 0.10.3 — Recuperación de avisos de Accesibilidad.

- Si macOS interrumpe temporalmente el alta de un observador de ventanas, Mosaico vuelve a intentarlo sin esperar un cambio de escritorio ni añadir sondeo permanente. Esto restaura la recepción de avisos de las apps afectadas.

English

- Tiling retries a window observer when macOS temporarily interrupts its Accessibility registration. This restores notifications for affected apps without waiting for a desktop change or adding permanent polling.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
La validación física de latencia y consumo sigue pendiente / Physical latency and energy validation is still pending.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
