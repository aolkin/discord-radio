import { analysisUrl, connectAnalysis } from './visualizer/analysis-socket.js';
import { brightnessModes, createVisualizer, styles, themes } from './visualizer/renderer.js';
import { loadSettings, saveSettings } from './visualizer/settings.js';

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
        visualizerSettings: loadSettings(),
        visualizerStatus: 'connecting',

        saveVisualizerSettings() {
            saveSettings(this.visualizerSettings);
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
