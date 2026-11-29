import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// The plugin compiles `.svelte.ts` modules (the reactive language) for the tests too.
export default defineConfig({ plugins: [svelte()], test: { include: ['src/**/*.test.ts'] } });
