import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { VitePWA } from 'vite-plugin-pwa';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const basePath = process.env.VITE_BASE_PATH || '/';
const certDir = path.resolve(__dirname, '../../.certs');
const certPath = path.join(certDir, 'dev.crt');
const keyPath = path.join(certDir, 'dev.key');
const useHttps =
  process.env.VITE_HTTPS === '1' && fs.existsSync(certPath) && fs.existsSync(keyPath);

export default defineConfig({
  base: basePath,
  plugins: [
    react(),
    tailwindcss(),
    VitePWA({
      registerType: 'autoUpdate',
      includeAssets: ['icon.svg', 'apple-touch-icon.png', 'pwa-192x192.png', 'pwa-512x512.png'],
      manifest: {
        name: 'MinoScan — Local-First PDF Scanner',
        short_name: 'MinoScan',
        description: 'Minimal, private, zero-friction AI PDF scanner with on-device OCR, true redaction, and smart invoice extraction.',
        theme_color: '#0f172a',
        background_color: '#f8fafc',
        display: 'standalone',
        orientation: 'portrait-primary',
        start_url: basePath,
        scope: basePath,
        icons: [
          {
            src: 'pwa-192x192.png',
            sizes: '192x192',
            type: 'image/png',
          },
          {
            src: 'pwa-512x512.png',
            sizes: '512x512',
            type: 'image/png',
          },
          {
            src: 'pwa-512x512.png',
            sizes: '512x512',
            type: 'image/png',
            purpose: 'any maskable',
          },
        ],
      },
      workbox: {
        maximumFileSizeToCacheInBytes: 15 * 1024 * 1024,
        globPatterns: ['**/*.{js,css,html,ico,png,svg,wasm}'],
        runtimeCaching: [
          {
            urlPattern: ({ url }) =>
              url.hostname.includes('tessdata.projectnaptha.com') ||
              url.hostname.includes('cdn.jsdelivr.net'),
            handler: 'CacheFirst',
            options: {
              cacheName: 'minoscan-ocr-models',
              expiration: {
                maxEntries: 20,
                maxAgeSeconds: 60 * 60 * 24 * 90,
              },
              cacheableResponse: {
                statuses: [0, 200],
              },
            },
          },
        ],
      },
    }),
  ],
  worker: {
    format: 'es',
  },
  optimizeDeps: {
    include: ['tesseract.js'],
  },
  server: {
    port: 5173,
    host: true,
    allowedHosts: true,
    https: useHttps
      ? {
          cert: fs.readFileSync(certPath),
          key: fs.readFileSync(keyPath),
        }
      : undefined,
  },
  preview: {
    port: 4173,
    host: true,
    allowedHosts: true,
  },
});
