import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig, lazyPlugins } from 'vite-plus';

export default defineConfig({
    plugins: lazyPlugins(() => [react(), tailwindcss()]),
    publicDir: false,
    build: {
        outDir: 'site',
        emptyOutDir: false,
        rollupOptions: {
            input: 'resources/js/site/road.tsx',
            output: { entryFileNames: 'road.js', codeSplitting: false },
        },
    },
});
