import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

// The UI is served by `datarescue serve` from the built `dist` directory. In
// development, API calls are proxied to the local engine on port 8787.
export default defineConfig({
  base: './',
  plugins: [react()],
  server: {
    host: '127.0.0.1',
    port: 5174,
    proxy: {
      '/api': {
        target: 'http://127.0.0.1:8787',
        changeOrigin: false,
      },
    },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
  },
})
