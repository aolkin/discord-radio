import { apiRequest, bodyOrStatus } from './api.js';
import {
    blankRow,
    blankSegmentDefaults,
    convertObject,
    fieldFromServer,
    fieldToServer,
    maxDuration,
    minDuration,
    segmentDefaultsBlocks,
    segmentDefaultsFromServer,
    segmentDefaultsToServer,
    signalPresetEntryFields,
    toggleTtsConfig,
    weight,
} from './form-fields.js';
import { playlistToForm } from './playlists.js';
import { newItem, registryEditor } from './registry-editor.js';
import { shareOf } from './weights.js';

const playlistWeight = { ...weight, min: 1 };

const playlistModeFields = [
    { key: 'playback', label: 'Playback', type: 'select', options: ['single', 'all'], default: 'single' },
    {
        key: 'order',
        label: 'Order',
        type: 'select',
        options: ['weighted', 'sequential', 'shuffle'],
        default: 'weighted',
    },
];

const playlistReferenceFields = [
    { key: 'playlist', label: 'Playlist', type: 'text' },
    playlistWeight,
    ...playlistModeFields,
];

const rotations = [
    {
        key: 'signal_presets',
        label: 'Signal Preset Rotation',
        addLabel: '+ Add Signal Preset',
        entryFields: signalPresetEntryFields,
        rowClass: 'compact-row-signal',
    },
    {
        key: 'channel_statuses',
        label: 'Channel Status Rotation',
        addLabel: '+ Add Channel Status',
        entryFields: [{ key: 'status', label: 'Status', type: 'text' }, weight, minDuration, maxDuration],
        rowClass: 'compact-row-status',
    },
];

function convertRotations(source, convert) {
    return Object.fromEntries(
        rotations.map(({ key, entryFields }) => [
            key,
            {
                entries: source[key].entries.map((row) => convertObject(entryFields, row, convert)),
            },
        ]),
    );
}

function toForm(name, config) {
    return {
        name,
        playlists: Object.entries(config.playlists).map(([playlist, reference]) => ({
            ...convertObject(playlistReferenceFields, { playlist, ...reference }, fieldFromServer),
            segment_defaults: segmentDefaultsFromServer(reference.segment_defaults),
        })),
        ...convertRotations(config, fieldFromServer),
    };
}

function toBody(form) {
    return {
        playlists: Object.fromEntries(
            form.playlists.map((reference) => {
                const { playlist, ...settings } = convertObject(playlistReferenceFields, reference, fieldToServer);
                return [
                    playlist,
                    { ...settings, segment_defaults: segmentDefaultsToServer(reference.segment_defaults) },
                ];
            }),
        ),
        ...convertRotations(form, fieldToServer),
    };
}

function blankForm() {
    return {
        name: '',
        playlists: [],
        ...Object.fromEntries(rotations.map(({ key }) => [key, { entries: [] }])),
    };
}

function newReference(playlist) {
    return { ...blankRow(playlistReferenceFields), playlist, segment_defaults: blankSegmentDefaults() };
}

function referenceBlocks(reference, index) {
    return segmentDefaultsBlocks(reference.segment_defaults, ['playlists', index, 'segment_defaults']);
}

function blocks(form) {
    return [
        ...form.playlists.flatMap((reference, index) => [
            {
                row: reference,
                fields: playlistReferenceFields,
                title: `Playlist ${reference.playlist}`,
                path: ['playlists', index],
            },
            ...referenceBlocks(reference, index).map((block) => ({
                ...block,
                title: `Playlist ${reference.playlist}: ${block.label}`,
            })),
        ]),
        ...rotations.flatMap(({ key, label, entryFields }) =>
            form[key].entries.map((row, index) => ({
                row,
                fields: entryFields,
                title: `${label} ${index + 1}: ${row[entryFields[0].key]}`,
                path: [key, 'entries', index],
            })),
        ),
    ];
}

function formErrors(form) {
    const names = form.playlists.map((reference) => reference.playlist).filter((name) => name !== '');
    return new Set(names).size === names.length ? [] : ['Each playlist can appear only once'];
}

const djConfigEditor = registryEditor({
    path: '/api/dj-configs',
    prefix: 'djConfig',
    nameInput: 'dj-config-editor-name',
    list: 'djConfigs',
    kind: 'dj-configs',
    label: 'DJ config',
    toForm,
    toBody,
    blankForm,
    blocks,
    formErrors,
    afterSave() {
        return this.loadDjConfigPlaylists();
    },
});

export function djConfigs() {
    return {
        ...djConfigEditor.state(),
        ...djConfigEditor.methods,
        djConfigRotations: rotations,
        djConfigWeightField: playlistWeight,
        djConfigModeFields: playlistModeFields,
        djConfigPlaylists: {},
        djConfigSavedPlaylists: {},
        djConfigChancesOpen: false,
        djConfigExpanded: {},
        playlistCreateFor: null,

        async loadDjConfigPlaylists() {
            await this.loadDjConfigs();
            const entries = await Promise.all(
                this.djConfigs.map(async (name) => {
                    try {
                        const response = await apiRequest(`/api/dj-configs/${encodeURIComponent(name)}`, {
                            errorMessage: bodyOrStatus,
                        });
                        return [name, Object.keys((await response.json()).playlists)];
                    } catch (error) {
                        console.error(`Failed to load DJ config ${name}:`, error);
                        this.showToast(`Failed to load DJ config ${name}: ${error.message}`, 'error');
                        return [name, []];
                    }
                }),
            );
            this.djConfigPlaylists = Object.fromEntries(entries);
        },

        djConfigPlaylistOptions(reference) {
            return this.playlists.includes(reference.playlist) || reference.playlist === ''
                ? this.playlists
                : [...this.playlists, reference.playlist];
        },

        async loadDjConfigChancePlaylists() {
            const missing = [
                ...new Set(
                    this.djConfigForm.playlists
                        .map((reference) => reference.playlist)
                        .filter(
                            (name) =>
                                name !== '' && !this.drafts.playlists[name] && !(name in this.djConfigSavedPlaylists),
                        ),
                ),
            ];
            await Promise.all(
                missing.map(async (name) => {
                    try {
                        const response = await apiRequest(`/api/playlists/${encodeURIComponent(name)}`, {
                            errorMessage: bodyOrStatus,
                        });
                        this.djConfigSavedPlaylists[name] = playlistToForm(name, await response.json());
                    } catch (error) {
                        console.error(`Failed to load playlist ${name}:`, error);
                        this.showToast(`Failed to load playlist ${name}: ${error.message}`, 'error');
                    }
                }),
            );
        },

        djConfigChances() {
            return this.djConfigForm.playlists
                .map((reference, index) => ({ reference, share: this.weightShare(this.djConfigForm.playlists, index) }))
                .filter(({ reference }) => reference.playlist !== '')
                .map(({ reference, share }) => {
                    const playlist =
                        this.drafts.playlists[reference.playlist]?.form ??
                        this.djConfigSavedPlaylists[reference.playlist];
                    return {
                        playlist: reference.playlist,
                        loaded: playlist !== undefined,
                        entries: (playlist?.entries ?? []).map((entry, entryIndex) => ({
                            name: this.playlistEntryName(entry),
                            chance:
                                (share *
                                    shareOf(
                                        playlist.entries.map((row) => row.weight),
                                        entryIndex,
                                    )) /
                                100,
                        })),
                    };
                });
        },

        removeDjConfigPlaylist(index) {
            this.djConfigForm.playlists.splice(index, 1);
            this.djConfigExpanded = {};
        },

        djConfigUnusedPlaylists() {
            const used = this.djConfigForm.playlists.map((reference) => reference.playlist);
            return this.playlists.filter((name) => !used.includes(name));
        },

        addDjConfigPlaylist(playlist) {
            if (playlist === newItem) {
                this.playlistCreateFor = this.route.name;
                this.openItem('playlists', newItem);
                return;
            }
            this.djConfigForm.playlists.push(newReference(playlist));
        },

        addCreatedPlaylistToDjConfig(playlist) {
            const draft = this.drafts['dj-configs'][this.playlistCreateFor];
            if (!draft) {
                return;
            }
            draft.form.playlists.push(newReference(playlist));
            this.openItem('dj-configs', this.playlistCreateFor);
        },

        djConfigReferenceBlocks(reference, index) {
            return referenceBlocks(reference, index);
        },

        djConfigReferenceOpen(index) {
            return (
                this.djConfigExpanded[index] === true ||
                this.blocksInvalid(referenceBlocks(this.djConfigForm.playlists[index], index))
            );
        },

        toggleDjConfigReference(index) {
            this.djConfigExpanded[index] = !this.djConfigExpanded[index];
        },

        djConfigReferenceChangeCount(index) {
            const savedCount = this.openDraft('dj-configs')?.saved.playlists.length ?? 0;
            return index < savedCount
                ? this.sectionChangeCount('dj-configs', ['playlists', index, 'segment_defaults'])
                : 0;
        },

        toggleDjConfigReferenceTtsConfig(reference) {
            toggleTtsConfig(reference.segment_defaults);
        },

        addDjConfigRotationEntry(rotation) {
            const { entries } = this.djConfigForm[rotation.key];
            const row = blankRow(rotation.entryFields);
            if ('signal_preset' in row) {
                const used = entries.map((entry) => entry.signal_preset);
                row.signal_preset = this.presets.find((preset) => !used.includes(preset)) ?? '';
            }
            entries.push(row);
            this.focusWhenShown(`[data-rotation="${rotation.key}"] .compact-row:last-child input`);
        },
    };
}
