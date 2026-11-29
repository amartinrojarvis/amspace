AMSpace 0.10.2 — Cierre de pestañas, avisos nativos y robustez.

- Cerrar una pestaña ya no muestra un rechazo cuando macOS devuelve una respuesta ambigua y la ventana se cierra después. Guardar o cancelar sigue en manos de la aplicación.
- Los avisos usan tarjetas AppKit redondeadas, con icono y título, texto que se ajusta y aspecto claro u oscuro. No bloquean el ratón ni el teclado.
- Si una pulsación de ratón caduca durante una llamada de Accesibilidad, Mosaico retoma su trabajo pendiente sin repetir el gesto.

English

- Closing a tab no longer reports a refusal when the Accessibility reply is ambiguous and the window closes afterward. Saving and cancelling remain with the owning app.
- Feedback uses rounded AppKit cards with an icon, heading, wrapping text and light or dark appearance. The cards never take pointer or keyboard focus.
- When queued pointer input expires during an Accessibility call, Tiling resumes its pending work without replaying the gesture.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
La validación física de latencia y consumo sigue pendiente / Physical latency and energy validation is still pending.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
