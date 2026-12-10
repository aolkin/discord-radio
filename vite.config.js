import { cpSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { defineConfig } from 'vite';
import handlebars from 'vite-plugin-handlebars';

const portal = resolve(import.meta.dirname, 'portal');
const preview = resolve(import.meta.dirname, 'preview');

function inlineThemeScript() {
    const tag = '<script src="/src/theme.js"></script>';
    return {
        name: 'inline-theme-script',
        transformIndexHtml: {
            order: 'pre',
            handler(html) {
                if (!html.includes(tag)) {
                    throw new Error(`index.html does not contain ${tag}`);
                }
                const script = readFileSync(resolve(portal, 'src/theme.js'), 'utf8');
                return html.replace(tag, () => `<script>\n${script}</script>`);
            },
        },
    };
}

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
            cpSync(resolve(import.meta.dirname, 'src/audio/default_presets'), resolve(fixtures, 'signal-presets'), {
                recursive: true,
            });
        },
    };
}

export default defineConfig(({ mode }) => ({
    root: portal,
    build: {
        outDir: mode === 'preview' ? resolve(preview, 'dist') : resolve(portal, 'dist'),
        emptyOutDir: true,
        assetsDir: 'static',
    },
    plugins: [
        handlebars({ partialDirectory: resolve(portal, 'components') }),
        inlineThemeScript(),
        mode === 'preview' && previewSite(),
    ],
}));
