# Instrucciones del proyecto

- Después de cada cambio en el código, ejecuta `cargo build --release` para que el usuario pueda probar el ejecutable en `target/release/opencode-configurator.exe`.
- Ejecuta también `cargo test` si el cambio toca lógica en `src/model.rs` o `src/skills.rs`.
- Responde en español, breve y directo.
- Los textos de la interfaz están en `locales/<código>.json` (un fichero por idioma). Para añadir uno: crea el JSON y añade una línea en `LOCALES` de `src/i18n.rs`. La primera entrada (`en`) es el idioma de respaldo y una prueba comprueba que todos los idiomas tengan las mismas claves y marcadores.
