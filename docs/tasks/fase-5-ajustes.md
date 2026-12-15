# Fase 5.3 — Ajustes

**Estado: plan aprobado por Johan el 2026-11-16** (A1 y B con la opción propuesta).

Depende de: `Modal` (hoja inferior en teléfono), `motion-pref.ts` (ya portado), `TopBar` (lápiz de
renombrar que aparece con `onRename`) y `BottomNav` («Más → Ajustes»). Los dos accesos ya llaman a
`abrirAjustes`, que hoy no hace nada (`App.tsx`, `TODO(fase-N)`).

Objetivo: el modal de Ajustes de la v1 con lo que tiene sentido en la v2, y `PATCH /user` para
renombrar (caracterización, fila 50; `fase-2-transversal.md`, decisión E).

Por dispositivo: desde el 2026-11-16 los módulos se prueban e instalan en la tablet; el teléfono se
actualiza después, de una vez.

---

## Lo que hace la v1

`frontend/src/components/layout/SettingsModal.tsx` (285 líneas) y `PATCH /user`:

| Sección | v1 | En la v2 |
|---|---|---|
| Ruta del vault de Obsidian | Campo y «Guardar ruta» | **Se elimina**: el diario ya no exporta al vault (fila 41) |
| Movimiento | `select` «Seguir al sistema / Siempre / Reducido» | Igual; `motion-pref.ts` ya existe. Cambia el texto de ayuda (Android, no Windows) |
| Respaldo | Copias locales automáticas, «Respaldar ahora», descargar `.db`/JSON, restaurar | Decisión A |
| Actualizaciones | Updater de Tauri con firma | **No aplica**: la APK se instala con `adb`. Solo la versión instalada (decisión C) |
| Nombre (en `TopBar`) | Lápiz → `PATCH /user {name}`; vacío o solo espacios se ignora | `PATCH /user {name}` (decisión B) |

## Decisiones

- **A. Respaldo.** En la v2 el respaldo vive fuera del dispositivo: export diario de D1 a un repo
  privado, más los 7 días de time travel de D1 (ADR 0006, ensayado en la 3.3). Propuesta **A1**: la
  sección solo lo explica en una línea y no tiene botones. **A2**: añadir `GET /export` (todas las
  tablas en JSON) para descargar. Esto cuesta CPU y lecturas de D1 en cada descarga: ~15 000 filas
  en un request, sin medir contra los 10 ms. Queda para después si hace falta.
- **B. `PATCH /user` solo con `name`.** El nombre se recorta. Si queda vacío o pasa de 40
  caracteres, la respuesta es 422. En la v1, vacío se ignoraba con 200 y no había tope: es una
  diferencia nueva en la tabla. Va por la cola, como toda escritura (ADR 0008), así que se puede
  renombrar sin señal. La validación vive en `domain` (`user::normalize_name`).
- **C. Versión instalada.** Una línea con la versión de la app (`@capacitor/app`, `getInfo()`, en
  Android; la de `package.json` en la web). No hay botón de actualizar.
- **Fuera:** «olvidar el token». Rotar un token ya lo cubre el 401, que vuelve a pedirlo
  (`TokenGate`).

## 5.3.1 — Dominio y worker

- `domain/src/user.rs`: `normalize_name(&str) -> Result<String, InvalidName>`. Tests: recorte,
  vacío, solo espacios, 40 y 41 caracteres (contados en `char`, no en bytes: «Ñ» cuenta uno).
- `PATCH /user` (con token): `{ "name": "..." }` → 200 con el usuario, como `GET /user`. Sin
  `name`, o con otra clave, 422. Test de `grimoire-worker` contra SQLite.

Terminado: verificación de `AGENTS.md` en verde y `curl` local con token desechable (200, 422 vacío,
422 de 41 caracteres, 401 sin token).

## 5.3.2 — App

- `components/layout/SettingsModal.tsx`: port del modal de la v1 con las secciones de la tabla.
  Usa `Modal` y `Field`; ningún componente nuevo.
- `userActions.rename` por la cola. `TopBar` recibe `onRename`, y el lápiz aparece.
- `App.tsx`: `abrirAjustes` abre el modal. Salen los `TODO(fase-N)` de Ajustes y de renombrar.
- Tests: el modal cambia la preferencia de movimiento y renombrar encola un `PATCH /user`.

Terminado: `npm run typecheck && npm test && npm run build`, y capturas del modal en el teléfono
(hoja inferior, ≈393×852) y la tablet (≈1280×800).

## 5.3.3 — Deploy y cierre

- Con el «sí» de Johan: `npm run build`, `wrangler deploy` y APK de release en la tablet. En la
  tablet: renombrar, recargar, y comprobar que el nombre nuevo sale en `GET /user`.
- `ROADMAP.md`: Ajustes tachado.

---

## Hallazgos

- **5.3.1** (2026-11-16). `domain::user::normalize_name` y `PATCH /user` en `worker/src/user.rs`.
  La respuesta es la de `GET /user` (`rename` llama a `read` después de escribir), así que
  también asienta los días pendientes, como cualquier lectura del usuario. El cuerpo lleva
  `deny_unknown_fields`: sin `name`, o con otra clave, 422. En local con un token desechable:
  «  Escriba Ñandú  » se guarda recortado, con la «Ñ» intacta, y `GET /user` lo devuelve igual.
  Solo espacios da 422, 40 «Ñ» (80 bytes) dan 200, 41 dan 422 y sin token 401. Ojo al probar con
  `curl` desde Git Bash: manda la «Ñ» en otra codificación y el servidor responde 422 «invalid
  unicode»; las pruebas con UTF-8 se hicieron desde Python. Fila 54 en `caracterizacion-v1.md`.
  Tests: 111 del dominio (3 nuevos) y 53 del worker (1 nuevo).
- **5.3.2** (2026-11-16). `components/layout/SettingsModal.tsx` se abre desde el engranaje de la
  `TopBar` y desde «Más → Ajustes». Tiene nombre, movimiento y respaldo (solo texto, decisión A).
  **Desviaciones del plan:** (1) el nombre también se edita en el modal, porque en el teléfono la
  `TopBar` no lo muestra y no habría dónde renombrar; (2) **sin la línea de versión
  (decisión C)**: `versionName` de Android es «1.0» y nunca se ha subido, así que siempre diría lo
  mismo. Vuelve si se empieza a versionar la APK. Renombrar va por la cola
  (`userActions.rename`), y `applyUserQueue` muestra el nombre nuevo antes de que suba. Los
  inputs limitan a 40 caracteres, como el servidor. Salen los `TODO(fase-N)` de Ajustes y de
  renombrar. Con la D1 local en la tablet: «  Escriba Ñandú  » con Enter cierra el modal, la
  `TopBar` dice «Escriba Ñandú · Iniciado» y `GET /user` devuelve lo mismo. Luego se devolvió a
  «Grimoirista». El test del modal pone `MotionGlobalConfig.skipAnimations`: sin eso, happy-dom
  cancela la animación del `Modal` al desmontar y Motion lo reporta como `AbortError`. Capturas en
  `docs/capturas/fase-5-ajustes-*` (en el teléfono, hoja inferior). Tests: 228 de la app (4 nuevos).
- **5.3.3** (2026-12-15). Desplegado con el «sí» de Johan: versión `9e291a1a`, tras `typecheck`,
  tests y build de la app y `fmt`, `clippy -D warnings` y tests del worker. **Tablet (SM-P620):**
  release recompilada (`cap sync` + `assembleRelease`, JDK 21), SHA-256 del APK `341ba999…` (la huella del certificado, `e744e9a0…8bf8cc9`, no cambia), `install -r`.
  Prueba contra la D1 de producción, manejada por `adb`: el nombre «Grimoirista» pasó a
  «Prueba_Tablet», se vio en la `TopBar`, sobrevivió a `force-stop` y reinicio, y se devolvió a
  «Grimoirista». No se leyó `GET /user` con `curl` (el token solo está en la tablet).
  **Observación sin resolver:** las dos veces, el primer toque en «Guardar nombre» justo después de
  teclear no guardó y el segundo sí. Puede ser el teclado virtual quitándole el primer toque al botón,
  o un fallo real; falta reproducirlo con un dedo, no con `adb input`.
