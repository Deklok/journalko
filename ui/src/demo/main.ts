// The demo's page: the web's screens, with its site in the page. The clock is the games' before anything reads it,
// so every other module comes after it.
import { games, importing } from './site';

// The bar moves in seconds, not minutes.
const IMPORT_POLL_MS = 400;

games()
  .catch(() => {
    // The screens' first request asks for it again, and says it can't be reached if it still can't.
  })
  .then(() => import('../web/main'))
  .then(() => import('../web/session.svelte'))
  .then(({ refresh }) => setInterval(() => importing() && refresh(), IMPORT_POLL_MS));
