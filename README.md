# JournalKO

[Español](#journalko-es)

Track your 2XKO match history. JournalKO is a small Windows tray app: lightweight, reliable and free. It updates after each game ends. I made it with AI assistance (see [How it was made](#how-it-was-made)).

Download it from [journalko.pages.dev](https://journalko.pages.dev).

## What is JournalKO?

JournalKO sits in your tray while you play. When an online set ends, it writes it into your journal: every game, both teams, the score. Open the window whenever you want to look back.

There's no overlay, and it never shows another player's rank.

Your journal stays on your PC, in `%LOCALAPPDATA%\JournalKO`, and goes nowhere else.

## The screens

Home shows today and this week by set, your main team and your recent sets. While you play, it also shows the set you're playing right now: the score, and each game as it finishes.

History has every set you've played, game by game.

Characters is your roster: games, sets, win % and time on each character.

Training shows how long you've spent in the lab.

Rivals is your own record against people you've played. The ones with 5 games or more come first.

## What does it do?

On your PC it reads three things: the game's log, the player names in the game's last replay file, and the Riot Client's sign-in for your own account.

Over the internet it does three things:

- After each online game, it asks Riot's match-history service for that game's summary, with your own sign-in, and downloads it from the address Riot answers with. If the summary isn't ready yet or the request fails, it tries again, at most 5 times in all, then gives up. It never imports your older matches.
- It checks for updates when it starts and once a day. You can turn that off in the tray menu (Check for updates daily).
- When you press Send in Report a bug, it sends what you wrote, a diagnostic report and the app's log. No player names, no journal.

The Riot Client answers on your own PC (`127.0.0.1`). JournalKO does not check its certificate on that one local connection. It checks the certificate of every connection that goes over the internet.

Seen working on the Americas servers. Playing in another region? Open an issue and tell us if it works.

## Why does Windows warn me?

The installer isn't signed, so Windows may say "Windows protected your PC". To install anyway, click **More info**, then **Run anyway**.

## How it was made

I made JournalKO with AI assistance. I designed, directed, tested and reviewed every part of the system. The code is public for people who want to know what the code does.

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

In the app: **Report a bug** in the tray menu or in the window's top bar. If sending fails, open an issue with the bug form and attach `app.log` from `%LOCALAPPDATA%\JournalKO\diagnostics\`. It holds no player names and no player ids. **About JournalKO** in the tray shows your version.

## Riot Games

JournalKO isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

JournalKO was created under Riot Games' 'Legal Jibber Jabber' policy using assets owned by Riot Games. Riot Games does not endorse or sponsor this project.

## License

GPL-3.0, see [LICENSE](LICENSE). [NOTICE](NOTICE) says what the license does not cover: Riot's art, names and trademarks.

---

# JournalKO ES

Registra tu historial de partidas de 2XKO. JournalKO es una pequeña app de bandeja para Windows: ligera, confiable y gratis. Se actualiza al terminar cada partida. La hice con ayuda de IA (ver [Cómo se hizo](#cómo-se-hizo)).

Descárgala en [journalko.pages.dev](https://journalko.pages.dev).

## ¿Qué es JournalKO?

JournalKO espera en la bandeja mientras juegas. Cuando termina un set en línea, lo anota en tu diario: cada partida, los dos equipos, el marcador. Abre la ventana cuando quieras repasar.

No tiene overlay y nunca muestra el rango de otro jugador.

Tu diario se queda en tu PC, en `%LOCALAPPDATA%\JournalKO`, y no se envía a ningún lado.

## Las pantallas

Inicio muestra hoy y esta semana por set, tu equipo main y tus sets recientes. Mientras juegas, también muestra el set que estás jugando ahora: el marcador, y cada partida en cuanto termina.

Historial tiene cada set que has jugado, partida por partida.

Personajes es tu roster: partidas, sets, % de victorias y tiempo con cada personaje.

Lab muestra cuánto tiempo has pasado en el lab.

Rivales es tu propio récord contra la gente con la que has jugado. Primero los que llevan 5 partidas o más.

## ¿Qué hace?

En tu PC lee tres cosas: el log del juego, los nombres de jugadores del último replay del juego y la sesión del Riot Client de tu propia cuenta.

En línea hace tres cosas:

- Después de cada partida en línea, le pide al servicio de historial de partidas de Riot el resumen de esa partida, con tu propia sesión, y lo descarga de la dirección que Riot responde. Si el resumen todavía no está listo o la petición falla, lo vuelve a intentar, 5 veces como máximo en total, y luego se rinde. Nunca importa tus partidas anteriores.
- Busca actualizaciones al abrir y una vez al día. Puedes apagarlo en el menú de la bandeja (Buscar actualizaciones a diario).
- Cuando presionas Enviar en Reportar un error, manda lo que escribiste, un reporte de diagnóstico y el log de la app. Sin nombres de jugadores y sin tu diario.

El Riot Client responde en tu propia PC (`127.0.0.1`). JournalKO no revisa su certificado en esa única conexión local. Sí revisa el certificado de toda conexión que sale a internet.

Probado en los servidores de América. ¿Juegas en otra región? Abre un issue y cuéntanos si funciona.

## ¿Por qué Windows me avisa?

El instalador no está firmado, así que Windows puede decir "Windows protegió su PC". Para instalarlo igual, elige **Más información** y luego **Ejecutar de todas formas**.

## Cómo se hizo

Hice JournalKO con ayuda de IA. Diseñé, dirigí, probé y revisé cada parte del sistema. El código es público para quien quiera saber qué hace.

## Lo usas bajo tu propio riesgo

JournalKO es un proyecto de fans. Riot Games no lo respalda, y no refleja las opiniones de Riot Games ni de nadie involucrado oficialmente en producir o gestionar sus propiedades. Lo usas bajo tu propio riesgo.

## Compilado

Necesitas Windows 10 u 11, Rust (stable) y Node.js 22.

```
npm ci
npm ci --prefix ui
npm run tauri -- build --no-bundle
```

La app queda en `target\release\journalko.exe`. Las pruebas corren con `cargo test --workspace` y `npm --prefix ui test`.

Los retratos de personajes y los íconos de fuses son arte de Riot y no están en este repo, así que una compilación hecha con él muestra sustitutos (letras o nombres) en su lugar.

## Reportar un error

En la app: **Reportar un error** en el menú de la bandeja o en la barra de arriba de la ventana. Si el envío falla, abre un issue con el formulario de error y adjunta `app.log` de `%LOCALAPPDATA%\JournalKO\diagnostics\`. No lleva nombres ni ids de jugadores. **Acerca de JournalKO** en la bandeja muestra tu versión.

## Riot Games

JournalKO no está respaldado por Riot Games y no refleja las opiniones de Riot Games ni de nadie involucrado oficialmente en producir o gestionar las propiedades de Riot Games. Riot Games y todas sus propiedades asociadas son marcas comerciales o marcas registradas de Riot Games, Inc.

JournalKO se creó bajo la política "Legal Jibber Jabber" de Riot Games usando recursos propiedad de Riot Games. Riot Games no respalda ni patrocina este proyecto.

## Licencia

GPL-3.0, ver [LICENSE](LICENSE). [NOTICE](NOTICE) dice lo que la licencia no cubre: el arte, los nombres y las marcas de Riot.
