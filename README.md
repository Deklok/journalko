# JournalKO

[Español](#journalko-es)

Track your 2XKO match history. JournalKO is a small Windows tray app: lightweight, reliable and free. It updates after each game ends. I made it with AI assistance (see [How it was made](#how-it-was-made)).

Download it from [journalko.pages.dev](https://journalko.pages.dev).

## What is JournalKO?

JournalKO sits in your tray while you play. When you finish an online set, it saves every game with both teams and the score. Open the window whenever you want to look back.

There's no overlay, and it never shows another player's rank.

JournalKO saves your journal on your PC, in `%LOCALAPPDATA%\JournalKO`. Your games are only ever sent to me when you send a bug report, which includes a list of your sets, and if you link the app to the web version.

## The screens

Home shows today and this week by set, your main team and your recent sets. While you play, it also shows the set you're playing right now: the score, and each game as it finishes.

History has every set you've played, game by game.

Characters is your roster: games, sets, win % and time on each character.

Training shows how long you've spent in the lab.

Rivals is your own record against people you've played. The ones with 5 games or more come first.

## What does JournalKO do?

On your PC, it reads the game's log, the player names in the last replay file and the Riot Client's sign-in for your own account.

It goes online for this:

- After each online game, it asks Riot's match-history service for the summary, using your own sign-in, and downloads it from the address Riot answers with. If that fails or the summary isn't ready, it tries again, up to 5 times in all. It never imports your older matches. If you open it while the game is already running, it also picks up the games you played since you started the game.
- It looks for updates when it starts and once a day. You can turn that off in the tray menu (Check for updates daily).
- If you send a bug report, I get what you wrote, the app's log, and a list of your sets with dates, scores and who won each game. It doesn't include player names.
- If you connect your start.gg profile, it sends that profile and the day to look from to journalko.com, which asks start.gg for your 2XKO tournament sets. The site doesn't keep any of it, unless the app is linked: then your web account has the profile too. The Tournaments tab loads each tournament's picture from start.gg, which can see your IP address.
- If you link it to your web account, it sends which games make up each set, when they ended, your training sessions, this PC's name, your main team and your start.gg profile, if you connected it. It gets the games your account has and this PC doesn't, with your rivals' names, and deletes them when you unlink.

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

JournalKO se queda en la bandeja mientras juegas. Cuando terminas un set en línea, guarda cada partida con los dos equipos y el marcador. Abre la ventana cuando quieras repasar.

No tiene overlay y nunca muestra el rango de otro jugador.

JournalKO guarda tu diario en tu PC, en `%LOCALAPPDATA%\JournalKO`. Tus partidas solo me llegan en dos casos: cuando mandas un reporte de error, que incluye una lista de tus sets, y si vinculas la app a la versión web.

## Las pantallas

Inicio muestra hoy y esta semana por set, tu equipo main y tus sets recientes. Mientras juegas, también muestra el set que estás jugando ahora: el marcador, y cada partida en cuanto termina.

Historial tiene cada set que has jugado, partida por partida.

Personajes es tu roster: partidas, sets, % de victorias y tiempo con cada personaje.

Lab muestra cuánto tiempo has pasado en el lab.

Rivales es tu propio récord contra la gente con la que has jugado. Primero los que llevan 5 partidas o más.

## ¿Qué hace JournalKO?

En tu PC lee el log del juego, los nombres de jugadores del último replay y la sesión del Riot Client de tu propia cuenta.

Se conecta a internet para esto:

- Después de cada partida en línea, le pide el resumen al servicio de historial de partidas de Riot, con tu propia sesión, y lo descarga de la dirección que Riot responde. Si falla o el resumen no está listo, lo intenta otra vez, hasta 5 veces en total. Nunca importa tus partidas anteriores. Si lo abres con el juego ya abierto, también registra las partidas que jugaste desde que lo abriste.
- Busca actualizaciones al abrir y una vez al día. Puedes apagarlo en el menú de la bandeja (Buscar actualizaciones a diario).
- Si envías un reporte de error, me llega lo que escribiste, el log de la app y una lista de tus sets con fechas, marcadores y quién ganó cada partida. No incluye nombres de jugadores.
- Si conectas tu perfil de start.gg, manda ese perfil y desde qué día buscar a journalko.com, que le pide a start.gg tus sets de torneo de 2XKO. El sitio no guarda nada de eso, a menos que la app esté vinculada: entonces tu cuenta web también tiene el perfil. La pestaña Torneos carga la imagen de cada torneo desde start.gg, que puede ver tu dirección IP.
- Si la vinculas con tu cuenta web, manda qué partidas forman cada set, cuándo terminaron, tus sesiones de entrenamiento, el nombre de esta PC, tu equipo main y tu perfil de start.gg, si lo conectaste. Recibe las partidas que tu cuenta tiene y esta PC no, con los nombres de tus rivales, y las borra cuando la desvinculas.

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
