import { optionalSeconds, optionalText, presetText, ttsEncodingField } from './form-fields.js';

const tier = { key: 'tier', label: 'Tier', type: 'select', options: ['manual', 'override'], default: 'manual' };
const duration = (key, label) => ({ ...optionalSeconds(key, label), gameType: 'duration' });
const volume = { key: 'volume', label: 'Volume', type: 'number', step: 'any', min: 0, optional: true };
const playlistOption = (label, blankLabel) => ({
    key: 'playlist',
    label,
    type: 'select',
    optional: true,
    blankLabel,
    options: (app) => app.playlists,
    gameType: 'playlist',
});

const quoted = (text) => `"${text}"`;

export const djCommandTypes = {
    set_config: {
        label: 'Set DJ config',
        fields: [{ key: 'config', label: 'DJ config', type: 'select', options: (app) => app.djConfigs }],
        summary: (command) => `Set DJ config ${command.config}`,
    },
    advance: {
        label: 'Advance',
        fields: [playlistOption('Playlist', 'From DJ config')],
        summary: (command) => (command.playlist ? `Advance to playlist ${command.playlist}` : 'Advance'),
    },
    tts_message: {
        label: 'Say a TTS message',
        fields: [
            { key: 'message', label: 'Message', type: 'text', braces: true },
            volume,
            { key: 'loops', label: 'Loops', type: 'number', step: 1, min: 0, optional: true },
            { ...ttsEncodingField, optional: true },
            playlistOption('Defaults from playlist', 'None'),
        ],
        summary: (command) => `Say ${quoted(command.message)}`,
    },
    play_track: {
        label: 'Play a track',
        fields: [
            { key: 'filename', label: 'File', type: 'text' },
            volume,
            duration('start_position', 'Start Position (s)'),
            duration('duration', 'Duration (s)'),
        ],
        summary: (command) => `Play ${command.filename}`,
    },
    force_idle: {
        label: 'Go idle',
        fields: [presetText('signal_preset', 'Signal Preset', true), duration('duration', 'Duration (s)')],
        summary: (command) => (command.signal_preset ? `Go idle with ${command.signal_preset}` : 'Go idle'),
    },
    set_signal_preset: {
        label: 'Set signal preset',
        fields: [
            tier,
            presetText('preset', 'Signal Preset', true),
            duration('fade_duration', 'Fade Duration (s)'),
            duration('duration', 'Duration (s)'),
        ],
        summary: (command) =>
            command.preset
                ? `Set ${command.tier} signal preset ${command.preset}`
                : `Clear ${command.tier} signal preset`,
    },
    set_channel_status: {
        label: 'Set channel status',
        fields: [
            tier,
            {
                key: 'status',
                label: 'Status',
                type: 'select',
                options: ['fixed', 'unmanaged'],
                optional: true,
                blankLabel: 'Clear',
            },
            { ...optionalText('text', 'Text'), braces: true },
            duration('duration', 'Duration (s)'),
        ],
        summary: (command) =>
            ({
                fixed: `Set ${command.tier} channel status ${quoted(command.text)}`,
                unmanaged: `Leave ${command.tier} channel status unmanaged`,
                '': `Clear ${command.tier} channel status`,
            })[command.status],
        fromServer: ({ status, ...command }) =>
            typeof status === 'string'
                ? { ...command, status }
                : { ...command, status: status && 'fixed', text: status?.fixed },
        toServer: ({ status, text, ...command }) => ({
            ...command,
            status: status === 'fixed' ? { fixed: text } : status,
        }),
    },
};

const channelField = (label, channels) => ({
    key: 'channel_id',
    label,
    type: 'select',
    options: (app) => channels(app).map(({ channel_id, name }) => ({ value: channel_id, label: name })),
    gameType: 'channel',
});

export const commandTypes = {
    ...djCommandTypes,
    send_message: {
        label: 'Send a message',
        fields: [
            channelField('Channel', (app) => app.scheduleTextChannels),
            { key: 'content', label: 'Message', type: 'text', braces: true },
        ],
        summary: (command) => `Send ${quoted(command.content)} to channel ${command.channel_id}`,
    },
    trigger_messager: {
        label: 'Send a trigger to games',
        fields: [
            { ...channelField('Channel', (app) => app.scheduleTextChannels), optional: true, blankLabel: 'Any' },
            { ...optionalText('name', 'Title'), placeholder: 'Any', blankLabel: 'Any' },
            { key: 'trigger', label: 'Trigger', type: 'text' },
        ],
        summary: ({ trigger, name, channel_id }) =>
            `Send trigger ${quoted(trigger)} to every game${name ? ` named ${quoted(name)}` : ''}${channel_id ? ` in channel ${channel_id}` : ''}`,
    },
    activate_messager: {
        label: 'Activate or deactivate a game',
        fields: [
            channelField('Channel', (app) => app.scheduleTextChannels),
            { key: 'name', label: 'Title', type: 'text' },
            { key: 'active', label: 'Active', type: 'bool', default: 'true', gameType: 'yes_no' },
        ],
        summary: (command) =>
            `${command.active === 'true' ? 'Activate' : 'Deactivate'} game ${quoted(command.name)} in channel ${command.channel_id}`,
    },
    voice_channel: {
        label: 'Voice channel',
        fields: [
            {
                ...channelField('Channel', (app) => app.scheduleVoiceChannels),
                optional: true,
                blankLabel: 'None (leave voice)',
            },
        ],
        summary: (command) => (command.channel_id ? `Join voice channel ${command.channel_id}` : 'Leave voice'),
    },
};
