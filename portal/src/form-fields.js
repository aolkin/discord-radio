export const weight = { key: 'weight', label: 'Weight', type: 'number', step: 1, min: 0, default: 1 };
const seconds = (key, label, value) => ({ key, label, type: 'number', step: 'any', min: 0, default: value });
export const optionalSeconds = (key, label) => ({ ...seconds(key, label), optional: true });
export const presetText = (key, label, optional = false) => ({ key, label, type: 'text', optional, preset: true });
export const optionalText = (key, label) => ({ key, label, type: 'text', optional: true });

export const minDuration = seconds('min_duration_seconds', 'Min Duration (s)', 60);
export const maxDuration = seconds('max_duration_seconds', 'Max Duration (s)', 120);

export const noisePeriodFields = [
    minDuration,
    maxDuration,
    weight,
    optionalSeconds('fade_duration_seconds', 'Fade Duration (s)'),
];

export const signalPresetEntryFields = [presetText('signal_preset', 'Signal Preset'), ...noisePeriodFields];

export const entryPlaybackFields = [
    presetText('signal_preset', 'Signal Preset', true),
    optionalText('channel_status', 'Channel Status'),
    optionalText('announcement', 'Announcement'),
];

export function fieldFromServer(field, value) {
    if (field.type === 'strings') {
        return [...(value ?? [])];
    }
    if (value === null || value === undefined) {
        return '';
    }
    return field.type === 'bool' ? String(value) : value;
}

export function fieldToServer(field, value) {
    if (field.type === 'strings') {
        return value;
    }
    if (value === '') {
        return null;
    }
    return field.type === 'bool' ? value === 'true' : value;
}

export function fieldInvalid(field, value) {
    if (field.type === 'strings') {
        return value.some((item) => item === '');
    }
    if (value === '') {
        return !field.optional;
    }
    if (field.type !== 'number') {
        return false;
    }
    return (
        typeof value !== 'number' ||
        Number.isNaN(value) ||
        (field.step === 1 && !Number.isInteger(value)) ||
        (field.min !== undefined && value < field.min) ||
        (field.max !== undefined && value > field.max)
    );
}

export function convertObject(fields, source, convert) {
    return Object.fromEntries(fields.map((field) => [field.key, convert(field, source[field.key])]));
}

function blankValue(field) {
    if (field.type === 'strings') {
        return [];
    }
    if (field.optional) {
        return '';
    }
    return field.default ?? (field.type === 'number' ? 0 : '');
}

export function blankRow(fields) {
    return Object.fromEntries(fields.map((field) => [field.key, blankValue(field)]));
}

const loops = (key, label) => ({ key, label, type: 'number', step: 1, min: 0, default: 1 });

const segmentDefaultsFields = [
    presetText('signal_preset', 'Signal Preset', true),
    optionalText('channel_status', 'Channel Status'),
    { key: 'announcements', label: 'Announcements', type: 'strings' },
];

export const defaultTtsEncoding = 'hex';

const folderSuffix = '_audio_folder';

const folderKey = (encoding) => `${encoding}${folderSuffix}`;

export const ttsEncodingField = {
    key: 'encoding',
    label: 'Encoding',
    type: 'select',
    options: (app) => app.ttsEncodingNames(),
};

export const channelStatusHintField = { key: 'channel_status_hint', label: 'Channel Status Hint', type: 'bool' };

const ttsConfigBaseFields = [
    loops('loop_min', 'Loop Min'),
    loops('loop_max', 'Loop Max'),
    { ...ttsEncodingField, default: defaultTtsEncoding },
    { ...channelStatusHintField, default: 'true' },
];

function folderEncodings(row) {
    const named = Object.keys(row)
        .filter((key) => key.endsWith(folderSuffix))
        .map((key) => key.slice(0, -folderSuffix.length));
    return [...new Set([row.encoding, ...named])].filter(Boolean);
}

const ttsConfigFields = (row) => [
    ...ttsConfigBaseFields,
    ...folderEncodings(row).map((encoding) => optionalText(folderKey(encoding), `${encoding} Audio Folder`)),
];

function ttsConfigFromServer(config) {
    const folders = Object.entries(config.audio_folders ?? {}).map(([encoding, folder]) => [
        folderKey(encoding),
        folder,
    ]);
    const source = { ...config, ...Object.fromEntries(folders) };
    return convertObject(ttsConfigFields(source), source, fieldFromServer);
}

function ttsConfigToServer(form) {
    const { loop_min, loop_max, encoding, channel_status_hint, ...folders } = convertObject(
        ttsConfigFields(form),
        form,
        fieldToServer,
    );
    const audioFolders = Object.entries(folders)
        .filter(([, folder]) => typeof folder === 'string')
        .map(([key, folder]) => [key.slice(0, -folderSuffix.length), folder]);
    return { loop_min, loop_max, encoding, channel_status_hint, audio_folders: Object.fromEntries(audioFolders) };
}

function blankTtsConfig() {
    const row = blankRow(ttsConfigBaseFields);
    return { ...row, [folderKey(row.encoding)]: '' };
}

export function segmentDefaultsFromServer(segmentDefaults) {
    const source = segmentDefaults ?? {};
    return {
        ...convertObject(segmentDefaultsFields, source, fieldFromServer),
        tts_config: source.tts_config ? ttsConfigFromServer(source.tts_config) : null,
    };
}

export function segmentDefaultsToServer(form) {
    return {
        ...convertObject(segmentDefaultsFields, form, fieldToServer),
        tts_config: form.tts_config && ttsConfigToServer(form.tts_config),
    };
}

export function blankSegmentDefaults() {
    return { ...blankRow(segmentDefaultsFields), tts_config: null };
}

export function segmentDefaultsBlocks(segmentDefaults, path) {
    return [
        { row: segmentDefaults, fields: segmentDefaultsFields, label: 'Segment Defaults', path },
        ...(segmentDefaults.tts_config
            ? [
                  {
                      row: segmentDefaults.tts_config,
                      fields: ttsConfigFields(segmentDefaults.tts_config),
                      label: 'TTS Config',
                      path: [...path, 'tts_config'],
                  },
              ]
            : []),
    ];
}

export function toggleTtsConfig(segmentDefaults) {
    segmentDefaults.tts_config = segmentDefaults.tts_config ? null : blankTtsConfig();
}
