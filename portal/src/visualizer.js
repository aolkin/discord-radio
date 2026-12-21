import { analysisUrl, connectAnalysis } from './visualizer/analysis-socket.js';
import { brightnessModes, createVisualizer, defaultSettings, styles, themes } from './visualizer/renderer.js';

const storageKey = 'visualizer';

export const visualizerStatusText = {
    connecting: 'Connecting...',
    live: 'Live',
    offline: 'Disconnected. Retrying...',
};

export function visualizer() {
    return {
        visualizerStyles: styles,
        visualizerThemes: themes,
        visualizerBrightnessModes: brightnessModes,
        visualizerStatusText,
        visualizerSettings: { ...defaultSettings, ...JSON.parse(localStorage.getItem(storageKey)) },
        visualizerStatus: 'connecting',

        saveVisualizerSettings() {
            localStorage.setItem(storageKey, JSON.stringify(this.visualizerSettings));
        },
    };
}

document.addEventListener('alpine:init', () => {
    Alpine.directive('visualizer', (element, { expression }, { evaluateLater, effect, cleanup }) => {
        const read = evaluateLater(expression);
        const renderer = createVisualizer(element);
        let disconnect = null;
        effect(() => {
            read(({ guildId, ...settings }) => {
                renderer.configure(settings);
                disconnect ??= connectAnalysis(
                    analysisUrl(guildId, `${window.location.origin}/activity/`),
                    renderer,
                    (status) => element.dispatchEvent(new CustomEvent('visualizer-status', { detail: status })),
                );
            });
        });
        cleanup(() => {
            disconnect();
            renderer.destroy();
        });
    });
});
