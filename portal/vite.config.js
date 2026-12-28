import { cpSync } from 'node:fs';
import { resolve } from 'node:path';
import { defineConfig } from 'vite';
import handlebars from 'vite-plugin-handlebars';

const portal = import.meta.dirname;
const preview = resolve(portal, 'preview');

function previewSite() {
    let outDir;
    return {
        name: 'preview-site',
        configResolved(config) {
            outDir = config.build.outDir;
        },
        transformIndexHtml(html) {
            return {
                html: html.replaceAll('__BOT_NAME__', 'Preview Radio'),
                tags: [{ tag: 'script', attrs: { src: '/preview/mock.js' }, injectTo: 'head' }],
            };
        },
        writeBundle() {
            const fixtures = resolve(outDir, 'preview/fixtures');
            cpSync(resolve(preview, 'mock.js'), resolve(outDir, 'preview/mock.js'));
            cpSync(resolve(preview, 'fixtures'), fixtures, { recursive: true });
            cpSync(resolve(portal, '../src/audio/default_presets'), resolve(fixtures, 'signal-presets'), {
                recursive: true,
            });
            cpSync(resolve(portal, '../src/audio/dj/tts/default_encodings'), resolve(fixtures, 'tts-encodings'), {
                recursive: true,
            });
            cpSync(resolve(portal, '../src/messagers/games/default_games'), resolve(fixtures, 'games'), {
                recursive: true,
            });
            cpSync(resolve(portal, '../examples/games'), resolve(fixtures, 'games'), { recursive: true });
            cpSync(resolve(portal, '../examples/dialogues'), resolve(fixtures, 'dialogues'), { recursive: true });
        },
    };
}

export default defineConfig(({ mode }) => ({
    root: portal,
    base: './',
    build: {
        outDir: mode === 'preview' ? resolve(preview, 'dist') : resolve(portal, 'dist'),
        emptyOutDir: true,
        assetsDir: 'static',
        rollupOptions: {
            input: { index: resolve(portal, 'index.html'), activity: resolve(portal, 'activity.html') },
        },
    },
    plugins: [handlebars({ partialDirectory: resolve(portal, 'components') }), mode === 'preview' && previewSite()],
}));
