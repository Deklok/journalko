import { WEB } from './transport';

// Whether the journal on screen has training: always in the app; on the web, when a linked PC sent some.
export const training = $state({ there: !WEB });
