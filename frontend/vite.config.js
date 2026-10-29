import { fileURLToPath, URL } from 'node:url';
import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

// 构建产物直接落到 fpk 的 www 目录，后端从这里托管静态资源。
// base 用相对路径，保证在飞牛桌面 iframe（可能挂在子路径）下资源也能加载。
export default defineConfig({
  plugins: [vue()],
  base: './',
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  build: {
    outDir: fileURLToPath(new URL('../fpk/app/www', import.meta.url)),
    emptyOutDir: true,
    target: 'es2020',
    chunkSizeWarningLimit: 1200,
  },
  server: {
    port: 5173,
    // 本地开发时把接口代理到 Rust 后端。
    proxy: {
      '/api': 'http://127.0.0.1:8788',
    },
  },
});
