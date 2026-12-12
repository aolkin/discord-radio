import { apiRequest, bodyOrStatus } from './api.js';
import {
    blankRow,
    blankSegmentDefaults,
    channelStatusHintField,
    convertObject,
    defaultTtsEncoding,
    entryPlaybackFields,
    fieldFromServer,
    fieldToServer,
    noisePeriodFields,
    optionalSeconds,
    optionalText,
    segmentDefaultsBlocks,
    segmentDefaultsFromServer,
    segmentDefaultsToServer,
    toggleTtsConfig,
    ttsEncodingField,
    weight,
} from './form-fields.js';
import { registryEditor } from './registry-editor.js';

const kinds = {
    track: {
        label: 'Track',
        identifier: 'filename',
        what: ['filename'],
        length: ['max_duration_seconds'],
        expansion: ['allow_subsection', 'volume', 'channel_status', 'announcement'],
        entryFields: [
            { key: 'filename', label: 'Filename', type: 'text' },
            weight,
            { ...optionalSeconds('max_duration_seconds', 'Max Duration (s)'), placeholder: 'Whole file' },
            { key: 'allow_subsection', label: 'Allow Subsection', type: 'bool', optional: true },
            { key: 'volume', label: 'Volume (0-2)', type: 'number', step: 'any', min: 0, max: 2, optional: true },
            ...entryPlaybackFields,
        ],
    },
    tts: {
        label: 'TTS Message',
        identifier: 'text',
        what: ['text'],
        length: ['loop_min', 'loop_max'],
        expansion: ['encoding', 'channel_status_hint', 'audio_folder', 'channel_status', 'announcement'],
        entryFields: [
            { key: 'text', label: 'Text', type: 'text' },
            weight,
            { key: 'loop_min', label: 'Loop Min', type: 'number', step: 1, min: 0, optional: true },
            { key: 'loop_max', label: 'Loop Max', type: 'number', step: 1, min: 0, optional: true },
            { ...ttsEncodingField, optional: true },
            { ...channelStatusHintField, optional: true },
            optionalText('audio_folder', 'Audio Folder'),
            ...entryPlaybackFields,
        ],
    },
    noise: {
        label: 'Noise',
        identifier: 'min_duration_seconds',
        what: [],
        length: ['min_duration_seconds', 'max_duration_seconds'],
        expansion: ['fade_duration_seconds', 'channel_status', 'announcement'],
        entryFields: [...noisePeriodFields, ...entryPlaybackFields],
    },
};

const sameRow = (a, b) => Alpine.raw(a) === Alpine.raw(b);

const isIn = (rows, entry) => rows.some((row) => sameRow(row, entry));

export function playlistToForm(name, playlist) {
    return {
        name,
        segment_defaults: segmentDefaultsFromServer(playlist.segment_defaults),
        entries: playlist.entries.map((entry) => {
            const kind = Object.keys(kinds).find((kindName) => kinds[kindName].identifier in entry);
            return { kind, ...convertObject(kinds[kind].entryFields, entry, fieldFromServer) };
        }),
    };
}

function toBody(form) {
    return {
        segment_defaults: segmentDefaultsToServer(form.segment_defaults),
        entries: form.entries.map((entry) => convertObject(kinds[entry.kind].entryFields, entry, fieldToServer)),
    };
}

function blankForm() {
    return {
        name: '',
        segment_defaults: blankSegmentDefaults(),
        entries: [],
    };
}

function entryName(entry) {
    if (entry.kind === 'noise') {
        return `Noise ${entry.min_duration_seconds}-${entry.max_duration_seconds}s`;
    }
    return entry[kinds[entry.kind].identifier];
}

function blocks(form) {
    return [
        ...segmentDefaultsBlocks(form.segment_defaults, ['segment_defaults']),
        ...form.entries.map((entry, index) => ({
            row: entry,
            fields: kinds[entry.kind].entryFields,
            label: `${kinds[entry.kind].label} Entry`,
            title: `Entry ${index + 1}: ${entryName(entry) || kinds[entry.kind].label}`,
            path: ['entries', index],
            index,
        })),
    ];
}

function formErrors(form) {
    if (form.entries.length === 0) {
        return ['Add at least one entry'];
    }
    return form.entries.some((entry) => typeof entry.weight === 'number' && entry.weight > 0)
        ? []
        : ['Give at least one entry a weight above 0'];
}

const playlistEditor = registryEditor({
    path: '/api/playlists',
    prefix: 'playlist',
    nameInput: 'playlist-editor-name',
    list: 'playlists',
    kind: 'playlists',
    label: 'playlist',
    toForm: playlistToForm,
    toBody,
    blankForm,
    blocks,
    formErrors,
    afterSave(created) {
        if (created) {
            this.addCreatedPlaylistToDjConfig(created);
        }
    },
});

const ttsFolderDebounceMs = 400;

const usesTts = (form) =>
    form.segment_defaults.tts_config !== null || form.entries.some((entry) => entry.kind === 'tts');

function ttsFolderWarning(encoding, { folder, missing_files: missingFiles }) {
    return missingFiles.length > 0 ? `${encoding} audio folder "${folder}" is missing ${missingFiles.join(', ')}.` : '';
}

function ttsFolderChecks(form) {
    const defaults = form.segment_defaults.tts_config;
    const entries = form.entries.filter((entry) => entry.kind === 'tts');
    const checks = (entries.length > 0 ? entries : [{}]).map((entry) => {
        const encoding = entry.encoding || defaults?.encoding || defaultTtsEncoding;
        const folder = (entry.audio_folder || defaults?.[`${encoding}_audio_folder`] || '').trim();
        return { encoding, folder };
    });
    return [...new Map(checks.map((check) => [`${check.encoding}\n${check.folder}`, check])).values()];
}

export function playlists() {
    let ttsFolderKey = null;
    let ttsFolderName = null;
    let ttsFolderTimer;

    return {
        ...playlistEditor.state(),
        ...playlistEditor.methods,
        playlistTtsFolderWarning: '',
        playlistMode: 'properties',
        playlistExpanded: {},
        playlistSelected: [],
        playlistKinds: kinds,
        playlistWeightField: weight,

        playlistUsers(playlist) {
            return this.djConfigs.filter((config) => this.djConfigPlaylists[config]?.includes(playlist));
        },

        togglePlaylistTtsConfig() {
            toggleTtsConfig(this.playlistForm.segment_defaults);
        },

        watchPlaylistTtsFolder() {
            const active = this.route.view === 'edit' && this.route.kind === 'playlists' && usesTts(this.playlistForm);
            const checks = active ? ttsFolderChecks(this.playlistForm) : [];
            const key = active ? `${this.route.name}\n${JSON.stringify(checks)}` : null;
            if (key === ttsFolderKey) {
                return;
            }
            const opened = ttsFolderName !== this.route.name;
            ttsFolderKey = key;
            ttsFolderName = this.route.name;
            clearTimeout(ttsFolderTimer);
            if (key === null) {
                this.playlistTtsFolderWarning = '';
                return;
            }
            ttsFolderTimer = setTimeout(
                async () => {
                    const warnings = await Promise.all(
                        checks.map(async ({ encoding, folder }) => {
                            try {
                                const query = folder === '' ? '' : `?folder=${encodeURIComponent(folder)}`;
                                const response = await apiRequest(`/api/tts-audio-folder/${encoding}${query}`, {
                                    errorMessage: bodyOrStatus,
                                });
                                return ttsFolderWarning(encoding, await response.json());
                            } catch (error) {
                                return `Could not check the ${encoding} audio folder: ${error.message}`;
                            }
                        }),
                    );
                    if (key === ttsFolderKey) {
                        this.playlistTtsFolderWarning = warnings.filter(Boolean).join(' ');
                    }
                },
                opened ? 0 : ttsFolderDebounceMs,
            );
        },

        playlistDefaultBlocks() {
            return segmentDefaultsBlocks(this.playlistForm.segment_defaults, ['segment_defaults']);
        },

        playlistColumn(entry, column) {
            const { entryFields } = kinds[entry.kind];
            return kinds[entry.kind][column].map((key) => entryFields.find((field) => field.key === key));
        },

        playlistPresetOptions(value) {
            return value === '' || this.presets.includes(value) ? this.presets : [...this.presets, value];
        },

        playlistEntryName: entryName,

        pickPlaylistFile(entry) {
            this.openFileBrowser({
                mode: 'file',
                prefix: 'tracks/',
                onSelect: (key) => {
                    entry.filename = `s3://${key}`;
                },
            });
        },

        pickPlaylistFiles() {
            this.openFileBrowser({
                mode: 'files',
                prefix: 'tracks/',
                onSelect: (keys) => {
                    for (const key of keys) {
                        this.playlistForm.entries.push({
                            kind: 'track',
                            ...blankRow(kinds.track.entryFields),
                            filename: `s3://${key}`,
                        });
                    }
                },
            });
        },

        addPlaylistEntry(kind) {
            this.playlistForm.entries.push({ kind, ...blankRow(kinds[kind].entryFields) });
            this.focusWhenShown('.playlist-grid-entries tbody:last-of-type .playlist-grid-cell input');
        },

        movePlaylistEntry(index, offset) {
            const target = index + offset;
            if (target < 0 || target >= this.playlistForm.entries.length) {
                return;
            }
            const [entry] = this.playlistForm.entries.splice(index, 1);
            this.playlistForm.entries.splice(target, 0, entry);
            this.playlistExpanded = {};
        },

        removePlaylistEntry(index) {
            this.playlistForm.entries.splice(index, 1);
            this.playlistExpanded = {};
        },

        playlistSelectedRows() {
            return this.playlistForm.entries.filter((entry) => isIn(this.playlistSelected, entry));
        },

        playlistAllSelected() {
            return (
                this.playlistForm.entries.length > 0 &&
                this.playlistSelectedRows().length === this.playlistForm.entries.length
            );
        },

        togglePlaylistSelectAll() {
            this.playlistSelected = this.playlistAllSelected() ? [] : [...this.playlistForm.entries];
        },

        togglePlaylistSelected(entry) {
            this.playlistSelected = isIn(this.playlistSelected, entry)
                ? this.playlistSelected.filter((row) => !sameRow(row, entry))
                : [...this.playlistSelected, entry];
        },

        playlistBulkDelete() {
            const rows = this.playlistSelectedRows();
            if (!confirm(`Delete ${rows.length} selected ${rows.length === 1 ? 'entry' : 'entries'}?`)) {
                return;
            }
            this.playlistForm.entries = this.playlistForm.entries.filter((entry) => !isIn(rows, entry));
            this.playlistSelected = [];
            this.playlistExpanded = {};
        },

        playlistBulkDuplicate() {
            const rows = this.playlistSelectedRows();
            this.playlistForm.entries = this.playlistForm.entries.flatMap((entry) =>
                isIn(rows, entry) ? [entry, { ...Alpine.raw(entry) }] : [entry],
            );
            this.playlistExpanded = {};
        },

        playlistBulkEqualize() {
            const rows = this.playlistSelectedRows();
            const total = rows.reduce((sum, row) => sum + (typeof row.weight === 'number' ? row.weight : 0), 0);
            const equal = Math.max(1, Math.round(total / rows.length));
            for (const row of rows) {
                row.weight = equal;
            }
        },
    };
}
