AMSpace 0.10.0 — Respuesta del mosaico por eventos.

- El mosaico atiende cambios de ventanas incluso con Borde apagado. Los atajos no dependen del movimiento del puntero. Al soltar un borde no se vuelve a animar el gesto que acabas de hacer.
- «Ajustar vecinas durante el arrastre», desactivado de fábrica, es independiente de la guía. macOS conserva el control de la ventana agarrada. Se respeta Reducir movimiento sin sobrescribir las preferencias.

English

- Tiling responds to window changes even with the border disabled. Shortcuts do not depend on pointer motion. Releasing a resize does not replay the gesture as a second animation.
- “Adjust neighboring windows while dragging” is independent of the guide and off by default. macOS retains control of the grabbed window. Reduce Motion does not overwrite your animation preference.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
La validación física de latencia y consumo sigue pendiente / Physical latency and energy validation is still pending.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
