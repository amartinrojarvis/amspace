AMSpace 0.10.4 — Entrega de gestos durante llamadas de Accesibilidad.

- Los eventos de ratón y pestañas esperan a que termine la operación en curso en lugar de reintentarse cada 10 ms. Se conserva el orden y no se reproduce un gesto caducado.
- Las trazas opcionales registran los descartes por caducidad, desbordamiento o cancelación.

English

- Mouse and tab events wait for the current operation to finish instead of retrying every 10 ms. Delivery remains ordered and expired gestures are not replayed.
- Optional traces record events dropped on expiry, overflow, or cancellation.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
La validación física de latencia y consumo sigue pendiente / Physical latency and energy validation is still pending.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
