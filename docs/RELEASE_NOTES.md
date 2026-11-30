AMSpace 0.10.17 — Estabilidad del mosaico.

- El mosaico vuelve a comprobar las ventanas cuando se recupera la lectura de macOS, incluso si las ventanas visibles no han cambiado.
- Si un aviso de apertura o cierre llega sin indicar la aplicación, el mosaico vuelve a comprobar las ventanas con reintentos limitados.
- Cerrar el selector sin aplicar una plantilla reanuda las colocaciones pendientes.
- Las ventanas verificadas siguen disponibles en los traslados y al volver a un escritorio, aunque su aplicación también publique entradas de Accesibilidad incompletas.
- Una entrada incompleta del compositor ya no impide organizar las demás ventanas.

English

- Tiling checks windows again after macOS inventory recovers, even when the visible windows have not changed.
- If a window opens or closes and macOS does not name its app, tiling checks again with bounded retries.
- Closing the picker without applying a layout resumes pending placements.
- Verified windows remain available for transfers and desktop reentry even when their app publishes incomplete Accessibility entries.
- An incomplete WindowServer entry no longer prevents other windows from tiling.

Universal Apple Silicon/Intel, macOS 13+. Firma ad hoc, sin Developer ID ni notarización / Ad hoc signed, no Developer ID or notarization.
Pruebas realizadas y límites físicos / Executed checks and physical limits:
https://github.com/amartinrojarvis/amspace/blob/main/docs/VALIDATION.md
