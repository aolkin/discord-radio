import { defaultSettings } from './renderer.js';

const storageKey = 'visualizer';

export function loadSettings() {
    return { ...defaultSettings, ...JSON.parse(localStorage.getItem(storageKey)) };
}

export function saveSettings(settings) {
    localStorage.setItem(storageKey, JSON.stringify(settings));
}
