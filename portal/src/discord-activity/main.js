import { DiscordSDK } from '@discord/embedded-app-sdk';
import { analysisUrl, connectAnalysis } from '../visualizer/analysis-socket.js';
import { brightnessModes, createVisualizer, styles, themes } from '../visualizer/renderer.js';
import { loadSettings, saveSettings } from '../visualizer/settings.js';

const statusText = {
    connecting: 'Connecting...',
    live: '',
    offline: 'The radio is not on in this server. Retrying...',
};

const status = document.querySelector('.status');
const settings = loadSettings();
const renderer = createVisualizer(document.querySelector('.visualizer'), settings);

for (const [name, options] of Object.entries({ style: styles, theme: themes, brightness: brightnessModes })) {
    const select = document.querySelector(`select[name="${name}"]`);
    select.append(...options.map(({ id, label }) => new Option(label, id, false, id === settings[name])));
    select.addEventListener('change', () => {
        settings[name] = select.value;
        renderer.configure(settings);
        saveSettings(settings);
    });
}

const discord = new DiscordSDK(document.querySelector('meta[name="discord-client-id"]').content);
await discord.ready();

if (discord.guildId) {
    connectAnalysis(analysisUrl(discord.guildId, window.location.href), renderer, (state, hello) => {
        status.textContent = statusText[state];
        if (hello?.voice_channel) {
            document.title = hello.voice_channel;
        }
    });
} else {
    status.textContent = "Launch the activity from the radio's voice channel.";
}
