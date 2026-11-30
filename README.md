# JournalKO

[Español](#journalko-en-español)

A small Windows tray app to view your own 2XKO match history and aggregate stats, updated after each game ends. Made with AI assistance (see [How it was made](#how-it-was-made)).

**Not released yet.** Testers get a private link. A download page comes with 1.0.

## What it does

JournalKO waits in the tray while you play. When an online set ends, it adds it to your journal: every game, the characters, the score. Open the window for:

- **Home**: the set you are playing and your sets of today and this week.
- **History**: every set, game by game.
- **Characters**: your roster, with games, sets, win % and time for each character.
- **Training**: your time in the lab.
- **Rivals**: your own history against people you have played, those with 5 games or more first.

It has no overlay, and it never shows another player's rank.

## What it reads and what it sends

On your PC it reads three things: the game's log, the player names in the game's last replay file, and the Riot Client's sign-in for your own account.

Over the internet it does three things:

- **One summary per finished online game.** With that sign-in it asks Riot's match-history service for the summary of the game you just finished, and downloads it from the address Riot answers with (on Amazon S3). If the summary isn't ready yet or the request fails, it asks again, at most 5 times in all, then gives up. It never imports your older match history.
- **An update check**, at start and once a day. Turn it off with **Check for updates daily** in the tray menu.
- **Report a bug**, only when you press Send: what you wrote, the app's diagnostic report and its log. They hold no player names and no journal.

The Riot Client answers on your own PC (`127.0.0.1`). JournalKO does not check its certificate on that one local connection. It checks the certificate of every connection that goes over the internet.

Your journal stays on your PC, in `%LOCALAPPDATA%\JournalKO`. It is sent nowhere.

## How it was made

I made JournalKO with AI assistance: I designed it, directed it and reviewed it.

## Use at your own risk

JournalKO is a fan project. It isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. You use it at your own risk.

## Build from source

You need Windows 10 or 11, Rust (stable) and Node.js 22.

```
npm ci
npm ci --prefix ui
npm run tauri -- build --no-bundle
```

The app is `target\release\journalko.exe`. Run the tests with `cargo test --workspace` and `npm --prefix ui test`.

The character portraits and fuse icons are Riot's art and are not in this repo, so a build from it shows stand-ins (letters or names) in their place.

## Report a bug

In the app: **Report a bug** in the tray menu or in the window's top bar. If sending fails, open an issue and attach `app.log` from `%LOCALAPPDATA%\JournalKO\diagnostics\`. It holds no player names and no player ids.

## Riot Games

JournalKO isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

JournalKO was created under Riot Games' 'Legal Jibber Jabber' policy using assets owned by Riot Games. Riot Games does not endorse or sponsor this project.

## License

GPL-3.0, see [LICENSE](LICENSE). [NOTICE](NOTICE) says what the license does not cover: Riot's art, names and trademarks.

---

# JournalKO en español

Una pequeña app de bandeja para Windows para ver tu propio historial de partidas de 2XKO y tus estadísticas, actualizada al terminar cada partida. Hecha con ayuda de IA (ver [Cómo se hizo](#cómo-se-hizo)).

**Todavía no sale.** Los testers reciben un enlace privado. La página de descarga llega con la 1.0.

## Qué hace

JournalKO espera en la bandeja mientras juegas. Cuando termina un set en línea, lo agrega a tu diario: cada partida, los personajes, el marcador. Abre la ventana para ver:

- **Inicio**: el set que estás jugando y tus sets de hoy y de esta semana.
- **Historial**: cada set, partida por partida.
- **Personajes**: tu roster, con partidas, sets, % de victorias y tiempo de cada personaje.
- **Lab**: tu tiempo en el lab.
- **Rivales**: tu propio historial contra la gente con la que has jugado, primero con quienes llevas 5 partidas o más.

No tiene overlay y nunca muestra el rango de otro jugador.

## Qué lee y qué envía

En tu PC lee tres cosas: el log del juego, los nombres de jugadores del último replay del juego y la sesión del Riot Client de tu propia cuenta.

Por internet hace tres cosas:

- **Un resumen por cada partida en línea terminada.** Con esa sesión le pide al servicio de historial de partidas de Riot el resumen de la partida que acabas de terminar, y lo descarga de la dirección que Riot responde (en Amazon S3). Si el resumen todavía no está listo o la petición falla, vuelve a pedirlo, 5 veces como máximo en total, y luego se rinde. Nunca importa tu historial de partidas anterior.
- **Una búsqueda de actualizaciones**, al abrir y una vez al día. Se desactiva con **Buscar actualizaciones a diario** en el menú de la bandeja.
- **Reportar un error**, solo cuando presionas Enviar: lo que escribiste, el reporte de diagnóstico de la app y su log. No llevan nombres de jugadores ni tu diario.

El Riot Client responde en tu propia PC (`127.0.0.1`). JournalKO no revisa su certificado en esa única conexión local. Sí revisa el certificado de toda conexión que sale a internet.

Tu diario se queda en tu PC, en `%LOCALAPPDATA%\JournalKO`. No se envía a ningún lado.

## Cómo se hizo

Hice JournalKO con ayuda de IA: yo lo diseñé, lo dirigí y lo revisé.

## Lo usas bajo tu propio riesgo

JournalKO es un proyecto de fans. Riot Games no lo respalda, y no refleja las opiniones de Riot Games ni de nadie involucrado oficialmente en producir o gestionar sus propiedades. Lo usas bajo tu propio riesgo.

> JournalKO is a fan project. It isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. You use it at your own risk.

## Compilarlo tú

Necesitas Windows 10 u 11, Rust (stable) y Node.js 22.

```
npm ci
npm ci --prefix ui
npm run tauri -- build --no-bundle
```

La app queda en `target\release\journalko.exe`. Las pruebas corren con `cargo test --workspace` y `npm --prefix ui test`.

Los retratos de personajes y los íconos de fuses son arte de Riot y no están en este repo, así que una compilación hecha con él muestra sustitutos (letras o nombres) en su lugar.

## Reportar un error

En la app: **Reportar un error** en el menú de la bandeja o en la barra de arriba de la ventana. Si el envío falla, abre un issue y adjunta `app.log` de `%LOCALAPPDATA%\JournalKO\diagnostics\`. No lleva nombres ni ids de jugadores.

## Riot Games

JournalKO no está respaldado por Riot Games y no refleja las opiniones de Riot Games ni de nadie involucrado oficialmente en producir o gestionar las propiedades de Riot Games. Riot Games y todas sus propiedades asociadas son marcas comerciales o marcas registradas de Riot Games, Inc.

JournalKO se creó bajo la política "Legal Jibber Jabber" de Riot Games usando recursos propiedad de Riot Games. Riot Games no respalda ni patrocina este proyecto.

El texto original, en inglés:

> JournalKO isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
>
> JournalKO was created under Riot Games' 'Legal Jibber Jabber' policy using assets owned by Riot Games. Riot Games does not endorse or sponsor this project.

## Licencia

GPL-3.0, ver [LICENSE](LICENSE). [NOTICE](NOTICE) dice lo que la licencia no cubre: el arte, los nombres y las marcas de Riot.
